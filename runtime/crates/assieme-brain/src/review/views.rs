//! What Review shows beside the diff: conflicts, a comparison, unsaved changes, overlaps and what reviewers said.
use super::*;

/// What Claude Code said in these rows of a transcript.
fn claude_said(rows: &[Map<String, Value>]) -> Vec<String> {
    let said = rows.iter().filter(|o| o.get("type").is_some_and(|t| t == "assistant"));
    said.filter_map(|o| adapters::text_of(&o.get("message").unwrap_or(&Value::Null)["content"]))
        .filter(|x| !x.is_empty())
        .collect()
}

/// What Codex said in these rows of a transcript.
fn codex_said(rows: &[Map<String, Value>]) -> Vec<String> {
    let payloads = rows.iter().filter_map(|o| o.get("payload"));
    payloads
        .filter(|p| p["type"] == "message" && p["role"] == "assistant")
        .map(|p| adapters::joined(p.get("content"), " ").unwrap_or_default())
        .collect()
}

/// What a transcript said so far, and where the next read of it starts.
#[derive(Clone)]
pub(super) struct Heard {
    when: SystemTime,
    ino: u64,
    end: u64,
    said: Vec<String>,
}

/// What the reviewer's note reads of an agent's branch, as `get` reads it.
pub(crate) struct NoteBranch {
    pub project: String,
    /// The branch it merges into, by its own name.
    pub base: String,
    pub branch: String,
    pub path: String,
    pub tip: String,
    /// None over `MAX_DIFF`, or when git could not make it.
    pub diff: Option<String>,
    /// The branch's files by `git diff --numstat`, known also over `MAX_DIFF`.
    pub changed: Vec<String>,
    pub ahead: usize,
    /// `git status` of the agent's copy; None when the copy is gone or git can't read it.
    pub uncommitted: Option<bool>,
    /// Whether the agent's pane is live; true when the runtime does not answer.
    pub live: bool,
    /// The team's other agents changing some of the same files, with those files.
    pub shared: Vec<(String, Vec<String>)>,
}

impl Review {
    /// What a transcript said. Review polls every few seconds, so only the lines added since the last call are read.
    pub(crate) fn heard(&self, path: &Path, codex: bool) -> Vec<String> {
        let Ok(meta) = std::fs::metadata(path) else { return vec![] };
        let (when, ino) = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), status::ino(&meta));
        let known = lock(&self.state).transcripts.get(path).cloned();
        // another file under this name, or a shorter one, is read from its start
        let mut h = known.filter(|h| h.ino == ino && h.end <= meta.len()).unwrap_or(Heard {
            when: SystemTime::UNIX_EPOCH,
            ino,
            end: 0,
            said: vec![],
        });
        if h.when == when {
            return h.said;
        }
        // from the last line's own end, as `rows_between` drops the line it starts in
        let Ok((rows, end)) = status::rows_between(path, h.end.saturating_sub(1)) else { return h.said };
        h.said.extend(if codex { codex_said(&rows) } else { claude_said(&rows) });
        (h.when, h.end) = (when, end);
        lock(&self.state).transcripts.insert(path.to_path_buf(), h.clone());
        h.said
    }

    /// The folder a Codex session works in, read once from its first line.
    fn codex_folder(&self, path: &Path) -> Option<String> {
        if let Some(known) = lock(&self.state).codex_folders.get(path) {
            return Some(known.clone());
        }
        let cwd = status::first_row(path).ok()?["payload"]["cwd"].as_str()?.to_string();
        lock(&self.state).codex_folders.insert(path.to_path_buf(), cwd.clone());
        Some(cwd)
    }

    /// What the agent in this folder said, from the transcripts both CLIs keep. Reviewers can't write files (Claude
    /// Code without Write, Codex in a read-only sandbox), but what they say is always recorded.
    pub(super) fn said(&self, path: &Path) -> Vec<String> {
        let real = std::fs::canonicalize(path).unwrap_or(path.to_path_buf());
        let home = PathBuf::from(crate::rules::home());
        let slug = crate::adapters::claude_project_name(&real.to_string_lossy());
        let mut out = vec![];
        for f in crate::util::glob(&home.join(".claude/projects").join(slug).join("*.jsonl")) {
            out.extend(self.heard(&f, false));
        }
        let meta = std::fs::metadata(path);
        let since = meta.and_then(|m| m.created().or_else(|_| m.modified())).unwrap_or(SystemTime::UNIX_EPOCH);
        // Codex keeps every project's sessions together: this folder's are those whose folder is this one once both
        // are canonical (reviewer::turn::sessions compares the folder as written)
        for f in crate::util::glob(&home.join(".codex/sessions/*/*/*/*.jsonl")) {
            // sessions older than this worktree can't be about it
            if std::fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|m| m >= since)
                && self.codex_folder(&f).is_some_and(|c| std::fs::canonicalize(c).is_ok_and(|c| c == real))
            {
                out.extend(self.heard(&f, true));
            }
        }
        out
    }

    /// What reviewers said about this branch. They are agents' words: bad lines are skipped, never fatal.
    pub(super) fn notes(&self, project: &str, role: &str, branch: &str) -> Vec<Value> {
        let root = Path::new(project).join(".assieme/worktrees");
        let ignored = Self::ignored(project);
        let mut authors: Vec<String> = std::fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        authors.sort();
        let mut out: Vec<Value> = vec![];
        for folder in authors {
            let author = folder.split('@').next().unwrap_or(&folder); // worktree::own_folder
            for found in NOTE.captures_iter(&self.said(&root.join(&folder)).join("\n")) {
                let Ok(n) = serde_json::from_str::<Value>(&found[1]) else { continue };
                let (Some(line), true) = (n["line"].as_i64(), n["branch"] == role || n["branch"] == branch) else {
                    continue;
                };
                let (file, text) = (text_of(&n["file"]), text_of(&n["text"]));
                let digest = sha1::Sha1::digest(format!("{author}\0{file}\0{line}\0{text}"));
                let id = crate::util::hex(&digest[..5]);
                let note = json!({"author": author, "file": file, "line": line, "text": text, "id": id});
                if !text.trim().is_empty() && !ignored.contains(&id) && !out.contains(&note) {
                    out.push(note);
                }
            }
        }
        out
    }

    /// The team's other agents whose branches change some of `mine`, each with those files.
    pub(super) fn overlaps(
        &self,
        project: &str,
        team: &str,
        role: &str,
        mine: &[String],
    ) -> Vec<(String, Vec<String>)> {
        let mut out = vec![];
        for (other, other_branch) in self.team_branches(project, team).iter().filter(|(o, _)| o != role) {
            let Ok(base) = self.base(project, other_branch) else { continue };
            let from = own_from(project, &base, other_branch);
            let theirs = git(project, &["diff", "--name-only", "-z", &format!("{from}...{other_branch}")]).out;
            let shared: BTreeSet<String> =
                theirs.split('\0').filter(|p| mine.iter().any(|m| m == p)).map(String::from).collect();
            if !shared.is_empty() {
                out.push((other.clone(), shared.into_iter().collect()));
            }
        }
        out
    }

    /// The plain diff the viewer reads, whatever the person's own git settings say.
    pub(super) fn plain_diff(cwd: &str, args: &[&str]) -> String {
        let plain =
            ["-c", "core.quotepath=off", "diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"];
        // a container agent's copy runs git with the brain's own config, quotePath off included, and no `-c`
        let plain = if worktree::is_clone(cwd) { &plain[2..] } else { &plain[..] };
        let out = git(cwd, &[plain, args].concat()).out;
        if out.len() > MAX_DIFF { String::new() } else { out }
    }

    /// The copy's uncommitted changes, the lines of its new files too. An index of its own, so the copy stays as it is.
    fn unsaved_diff(path: &str) -> std::io::Result<String> {
        let (_dir, index) = index_copy(path)?;
        let env = [("GIT_INDEX_FILE", index.as_os_str())];
        let step = |args: &[&str]| worktree::within(path, args, &env, git_limit(REVIEW_GIT_TIMEOUT));
        step(&["add", "--intent-to-add", "--", "."])?;
        let diff = ["diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "HEAD"];
        let quiet = if worktree::is_clone(path) { &[][..] } else { &["-c", "core.quotepath=off"][..] };
        let out = step(&[quiet, &diff].concat())?.stdout;
        Ok(if out.len() > MAX_DIFF { String::new() } else { String::from_utf8_lossy(&out).into_owned() })
    }

    /// Show conflicts: what merging would leave in each conflicting file, markers included, against the base.
    pub fn conflict_view(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let (project, base, branch, _) = self.worktree(team, role)?;
        let title = format!("Conflicts with {}", own_branch(&project, &base));
        let base = self.plan(&project, &base, &branch)?.onto.unwrap_or(base);
        let files = conflicts(&project, &base, &branch).unwrap_or_default();
        let tree = git(&project, &["merge-tree", "--write-tree", "--no-messages", &base, &branch]);
        let tree_id = tree.out.split_whitespace().next().unwrap_or("").to_string();
        let mut args = vec![base.as_str(), tree_id.as_str(), "--"];
        args.extend(files.iter().map(String::as_str));
        let diff =
            if files.is_empty() || tree_id.is_empty() { String::new() } else { Self::plain_diff(&project, &args) };
        Ok(json!({"title": title, "files": files, "diff": diff}))
    }

    /// Compare with another agent: the files both changed, from its branch to this one.
    pub fn compare_view(&self, team: &str, role: &str, other: &str) -> Result<Value, ReviewError> {
        let (project, base, branch, _) = self.worktree(team, role)?;
        let Some((_, theirs)) = self.team_branches(&project, team).into_iter().find(|(o, _)| o == other) else {
            return Err(err(format!("{other} has no branch in this team.")));
        };
        let names = |base: &str, b: &str| {
            git(&project, &["diff", "--name-only", "-z", &format!("{}...{b}", own_from(&project, base, b))]).out
        };
        let (mine, them) = (names(&base, &branch), names(&self.base(&project, &theirs)?, &theirs));
        let shared: Vec<&str> =
            mine.split('\0').filter(|p| !p.is_empty() && them.split('\0').any(|t| t == *p)).collect();
        let mut args = vec![theirs.as_str(), branch.as_str(), "--"];
        args.extend(shared.iter().copied());
        let diff = if shared.is_empty() { String::new() } else { Self::plain_diff(&project, &args) };
        Ok(json!({"title": format!("{role} compared with {other}"), "files": shared, "diff": diff}))
    }

    /// Show unsaved changes: what the agent's copy has not committed yet.
    pub fn unsaved_view(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let (_, _, _, path) = self.worktree(team, role)?;
        if !Path::new(&path).is_dir() {
            return Err(err(format!("{role}'s copy is gone.")));
        }
        // -z: "XY path", unquoted, and after a rename or copy (R, C) one more entry with its old path, skipped
        let status = git(&path, &["status", "--porcelain", "-z", "--untracked-files=all"]).out;
        let (mut files, mut entries) = (vec![], status.split('\0'));
        while let Some(e) = entries.next() {
            if let Some(path) = e.get(3..).filter(|p| !p.is_empty()) {
                files.push(path);
            }
            if e.starts_with(['R', 'C']) {
                entries.next();
            }
        }
        Ok(json!({"title": format!("{role}'s unsaved changes"), "files": files,
                   "diff": Self::unsaved_diff(&path).map_err(|e| err(e.to_string()))?}))
    }

    /// The branch, its tip, diff and counts as `get` reads them. Starts no test run.
    pub(crate) fn note_branch(&self, team: &str, role: &str) -> Result<NoteBranch, ReviewError> {
        let (project, base, branch, path) = self.worktree(team, role)?;
        let from = own_from(&project, &base, &branch);
        let diff = branch_diff(&project, &from, &branch);
        let (tip, ahead, uncommitted) =
            (tip(&project, &branch), self.ahead(&project, &base, &from, &branch), status(&path));
        let live = self.agent(team, role).map_or(true, |a| a["live"] == true);
        let files = self.files(&project, &from, &branch);
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        Ok(NoteBranch {
            diff: diff.filter(|d| d.len() <= MAX_DIFF),
            shared: self.overlaps(&project, team, role, &changed),
            changed,
            base: own_branch(&project, &base),
            project,
            branch,
            path,
            tip,
            ahead,
            uncommitted,
            live,
        })
    }
}
