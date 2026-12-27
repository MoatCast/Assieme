//! The brain's start-up wiring: every service, its socket methods and the 15-second loop that `asm brain` serves.
use crate::ladder::counting::Thresholds;
use crate::ladder::shadow;
use crate::prelude::*;
use crate::serve::tracked;
use crate::server::{Handler, Loop, typed};
use crate::util::lock;
use crate::{actions, activity, bridge, bringover, connect, live, menubar, newteam, preview, quiet, remote, review};
use crate::{schedule, scripts, serve, settings, setup, status, tasks, team, teammap};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

/// Where a team brought over came from.
#[derive(Deserialize)]
struct Origin {
    tool: String,
    label: String,
}

/// `team.start` and what comes with a team brought over (step 30): `scripts`, `allow_scripts`, `cards` and `origin`.
#[derive(Deserialize)]
struct StartTeam {
    project: String,
    task: String,
    roles: Vec<Value>,
    practices: Value,
    name: Option<String>,
    scripts: Option<BTreeMap<String, String>>,
    #[serde(default)]
    allow_scripts: Vec<String>,
    /// Private files the person ticked, for the agents' copies only.
    #[serde(default)]
    private_files: Vec<String>,
    #[serde(default)]
    cards: Vec<Value>,
    origin: Option<Origin>,
}

/// The brain's methods and its 15-second loop, which `asm brain` serves.
pub fn brain() -> (Arc<Methods>, Loop, Loop) {
    let home = PathBuf::from(crate::rules::home());
    let (claude, codex) = (home.join(".claude/projects"), home.join(".codex/sessions"));
    let (rt, teams) = (Runtime::new("assieme", None), newteam::teams_dir());
    let scheduled = || schedule::load().iter().filter_map(|x| x["team"].as_str().map(String::from)).collect();
    let starter = Arc::new(Starter::new(rt.clone(), teams.clone(), Box::new(scheduled)));
    // the gate hook and the ladder's nudges: the Runner decides, the brain acts, the gate answers the hook
    let (gate, outbox) = (crate::gate::Gate::default(), Arc::new(crate::ladder::nudge::Outbox::default()));
    let brain = Arc::new(
        Brain::new(claude.clone(), codex.clone(), rt.clone(), starter.clone(), Arc::new(Answers::new()))
            .with_nudges(gate.clone(), outbox.clone()),
    );
    let reviews = Arc::new(review::Review::new(rt.clone(), teams));
    activity::register_merge(reviews.clone());
    let previews = Arc::new(preview::Previews::new(reviews.clone()));
    previews.stop_left_behind();
    let stopper = previews.clone();
    // merging or discarding an agent's work stops its preview, and leaves none to bring back
    reviews.set_on_archive(Box::new(move |team, role| {
        crate::comeback::withdraw(team, Some(role));
        stopper.stop(team, role)
    }));
    let reads = brain.clone();
    // a view: the sessions are read once in 5 s, not at every look at a review
    reviews.set_reading(Box::new(move |team, role| reads.one_view(|| reads.reviewer_reading(team, role))));
    let menu = Arc::new(menubar::Menubar::new(brain.clone(), reviews.clone()));
    let watching = {
        let menu = menu.clone();
        move || menu.app_watching(None)
    };
    let announce = {
        let watching = watching.clone();
        move |title: &str, body: &str| {
            if !watching() {
                live::notify(title, body)
            }
        }
    };
    let (start, records) = (starter.clone(), starter.clone());
    let sched = Arc::new(schedule::Scheduler::new(
        rt.clone(),
        Box::new(move |p, t, r, pr, n| start.start(p, t, r, pr, n, None, &[])),
        Box::new(move || records.records()),
        Some(Box::new(announce)),
    ));
    let tools = Arc::new(crate::mcptools::Tools::new(rt.clone(), brain.clone(), starter.clone(), Some(sched.clone())));
    let me = tools.clone();
    let board = Arc::new(tasks::Board::new(brain.clone(), reviews.clone(), Box::new(move |a| me.me(a).ok())));
    let remotes = Arc::new(remote::Remotes::new(rt.clone()));
    crate::teammap::guard_folders(); // before the first handler or step reads a log
    let tidying = reviews.clone();
    std::thread::spawn(move || tidying.tidy()); // git and lsof can take seconds

    let mut table: Handlers = vec![];
    let snapshot = {
        let (rt, starter, tools, sched) = (rt.clone(), starter.clone(), tools.clone(), sched.clone());
        let (claude, codex) = (claude.clone(), codex.clone());
        move |_: Value, _: &_| {
            let now = status::now_utc();
            let mut out = serve::snapshot(&claude, &codex, now, &rt, starter.records())?;
            out["draft"] = json!(tools.draft_next());
            out["scheduled_teams"] = json!(sched.run_teams());
            out["failed_schedules"] = json!(schedule::Scheduler::failed_unseen());
            out["cut_off"] = json!(starter.cut_off());
            Ok(out)
        }
    };
    table.push(("brain.snapshot", Box::new(snapshot)));
    let running = starter.clone();
    table.push((
        "project.check",
        typed(move |p: BTreeMap<String, String>| {
            let path = p.get("path").map_or("", String::as_str);
            let mut out = newteam::project_check(path);
            if out["ok"] == true {
                out["running_team"] = json!(running.running_in(path));
            }
            Ok(out)
        }),
    ));
    table.push(("team.presets", Box::new(|_, _| Ok(newteam::presets(None)))));
    table.push(("projects.list", Box::new(|_, _| Ok(newteam::projects_list(None, &crate::adapters::home())))));
    let moved = starter.clone();
    let waiter = starter.clone();
    let starts = starter.clone();
    table.push((
        "team.set_project",
        typed(move |p: BTreeMap<String, String>| {
            let get = |k: &str| p.get(k).map_or("", String::as_str);
            moved.set_project(get("team"), get("project"))
        }),
    ));
    let start_team = {
        let remember = previews.clone();
        let budget_rt = rt.clone();
        typed(move |p: StartTeam| {
            let (mut roles, mut skipped) = (p.roles, vec![]);
            if let Some(o) = &p.origin {
                (roles, skipped) = bringover::not_running(&roles, &o.tool);
            }
            let scripts = p.scripts.unwrap_or_default();
            let mut got = starter.start_with_private(
                &p.project,
                &p.task,
                &newteam::one_lead(&roles),
                &p.practices,
                p.name.as_deref(),
                Some(&scripts),
                &p.allow_scripts,
                &p.private_files,
            )?;
            let team_name = got["team"].as_str().unwrap_or("").to_string();
            crate::budget::apply_default(&team_name, &budget_rt);
            tasks::fresh(&team_name, &p.task); // a new team, a new board; restarting a saved team keeps its cards
            crate::findings::fresh(&team_name); // and its findings
            if !p.task.trim().is_empty() {
                // its task as the first card, for its lead to move (start added one; the fresh board dropped it)
                let lead = roles.iter().find(|r| r["parent"].as_str().is_none_or(str::is_empty));
                let starts = lead.is_some_and(|r| !r["wait_for"].is_object());
                let _ = tasks::add_once(&team_name, p.task.trim(), lead.and_then(|r| r["name"].as_str()), starts);
            }
            if let Some(o) = &p.origin {
                let origin = json!({"tool": o.tool, "label": o.label});
                bringover::started(
                    got["team"].as_str().unwrap_or(""),
                    &p.project,
                    &roles,
                    &p.cards,
                    &scripts,
                    &origin,
                    &|a, b| remember.remember(a, b),
                );
            }
            if !skipped.is_empty() {
                got["skipped"] = skipped.into();
            }
            Ok(got)
        })
    };
    table.push(("team.start", start_team));
    table.push((
        "team.allow_script",
        typed(|p: BTreeMap<String, String>| {
            let get = |k: &str| p.get(k).map_or("", String::as_str);
            scripts::allow(get("team"), get("which"), get("line")).map(|()| Value::Null)
        }),
    ));
    table.push((
        "bringover.find",
        typed(|p: BTreeMap<String, Option<String>>| Ok(bringover::find(p.get("folder").and_then(|f| f.as_deref())))),
    ));
    table.push((
        "bringover.workspaces",
        typed(|p: BTreeMap<String, String>| bringover::workspaces(p.get("id").map_or("", String::as_str))),
    ));
    #[derive(Deserialize)]
    struct Suggest {
        project: String,
        size: Value,
        review: Value,
        budget: Value,
        #[serde(default)]
        task: String,
        models: Option<Value>,
    }
    table.push((
        "team.suggest",
        typed(|p: Suggest| {
            Ok(newteam::suggest(&p.project, &p.size, &p.review, &p.budget, &p.task, p.models.as_ref())?)
        }),
    ));
    table.push((
        "team.improve_brief",
        typed(|p: BTreeMap<String, Value>| {
            Ok(newteam::improve_brief(p["project"].as_str().unwrap_or(""), &p["role"])?)
        }),
    ));
    table.push((
        "team.edit_draft",
        typed(|p: BTreeMap<String, Value>| {
            let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
            let roles = p.get("roles").and_then(Value::as_array).cloned().unwrap_or_default();
            let agent = Some(text("agent")).filter(|a| !a.is_empty());
            Ok(newteam::edit_draft(text("project"), text("task"), &roles, text("words"), agent)?)
        }),
    ));
    table.push((
        "team.rule_draft",
        typed(|p: BTreeMap<String, String>| {
            Ok(newteam::rule_draft(
                p.get("project").map_or("", String::as_str),
                p.get("words").map_or("", String::as_str),
            )?)
        }),
    ));
    table.extend(teammap::Brain::handlers(brain.clone()));
    let note_reviews = reviews.clone();
    let removes = reviews.clone();
    table.push((
        "review.remove",
        typed(move |p: BTreeMap<String, String>| removes.remove(p.get("id").map_or("", String::as_str), &starts)),
    ));
    let counts = brain.clone();
    let who = tools.clone();
    table.extend(review::agent_handlers(reviews.clone(), move |a| who.me(a).map(|(team, role, _)| (team, role))));
    table.extend(review::Review::handlers(reviews).into_iter().map(|(name, h)| {
        if name != "review.waiting" {
            return (name, h);
        }
        let counts = counts.clone();
        let noted: Handler = Box::new(move |p, c| {
            let got = h(p, c)?;
            counts.note_to_review(got.as_array().map_or(&[], Vec::as_slice)); // `teams.list` counts from it
            Ok(got)
        });
        (name, noted)
    }));
    table.extend(crate::reviewer::sources::handlers(Arc::new(crate::reviewer::sources::Reviewer {
        reviews: note_reviews,
    })));
    table.extend(crate::mcptools::Tools::handlers(tools));
    table.extend(tasks::Board::handlers(board));
    table.extend(schedule::Scheduler::handlers(sched.clone()));
    table.extend(connect::handlers());
    table.extend(menubar::Menubar::handlers(menu));
    table.extend(setup::handlers(rt.clone()));
    table.extend(preview::Previews::handlers(previews.clone()));
    let mut table = remote::Remotes::wrap(remotes.clone(), table);
    table.extend(remote::remote_handlers()); // what a Mac's brain asks of this one
    // hook signals, never routed to another machine: `wrap` would look up the machines on every hook
    let signals =
        Arc::new(crate::signals::Signals::on_disk(crate::signals::file_path(), crate::signals::SIGNALS_FILE_MAX));
    table.extend(crate::signals::Signals::handlers(signals));
    // the gate hook, before each tool call: in memory only, and never routed either
    table.extend(crate::gate::Gate::handlers(gate.clone()));
    table.extend(crate::queue::handlers());
    // a session's requests to the app on this Mac: never routed, so a team on another machine keeps its full name
    table.extend(crate::appwindow::handlers(Arc::new(crate::appwindow::Requests::default()), rt.clone()));

    // step 18a: assistants reach the same actions, routed the same way. The actions see the table without themselves.
    let shared: Vec<(&'static str, Arc<Handler>)> = table.into_iter().map(|(n, h)| (n, Arc::new(tracked(h)))).collect();
    let fill = |extra: Handlers| {
        let mut methods = crate::methods();
        for (name, h) in &shared {
            let h = h.clone();
            methods.insert(name, Box::new(move |p, c| h(p, c)));
        }
        extra.into_iter().for_each(|(name, h)| methods.insert(name, tracked(h)));
        Arc::new(methods)
    };
    let methods = fill(actions::handlers(fill(vec![])));
    bridge::start(methods.clone(), "127.0.0.1"); // container agents' team tools
    crate::comeback::forget_look(); // its first look settles what was cut off meanwhile
    crate::panes::lost_answers(); // answers held when the brain last stopped never went

    let mut steps = Loop::default();
    let noted = rt.clone();
    let note_folders = move || {
        if let Ok(rows) = team::status(&noted, None) {
            crate::teammap::note_folders(&rows);
        }
    };
    steps.step("folders", Box::new(note_folders.clone())); // before the steps that read the logs
    let (shadow_claude, shadow_codex) = (claude.clone(), codex.clone());
    let (c, x, w) = (claude, codex, watching.clone());
    steps.step("watch", Box::new(move || notify_and_deliver(&c, &x, !w())));
    let changer = brain.clone();
    let (b, w) = (brain, watching.clone());
    steps.step("brain", Box::new(move || drop(b.tick(None, (!w()).then_some(&live::notify as &Notify)))));
    // The intelligence ladder gets its own loop: its log reads and tree hashes never delay
    // notifications or the steps below.
    let shadow = shadow::Runner::with_nudges(Thresholds::default(), gate, outbox);
    let mut ladder = Loop::default();
    ladder.step("folders", Box::new(note_folders));
    ladder.step(
        "shadow",
        Box::new(move || {
            let now = status::now_utc();
            drop(shadow.tick(&shadow::agents_now(&shadow_claude, &shadow_codex, now), now, None));
        }),
    );
    let s = sched;
    steps.step("schedule", Box::new(move || s.tick()));
    steps.step("briefs", Box::new(team::rearm)); // briefs a brain stopped before sending
    let early = waiter.clone();
    steps.step("early", Box::new(move || early.hand_over()));
    let checked = Mutex::new(0i64);
    steps.step(
        "waiting",
        Box::new(move || {
            // once a minute: a sign-in check runs the agent's own status command
            let now = status::now_utc().as_second();
            let mut last = crate::util::lock(&checked);
            if now - *last >= 60 {
                *last = now;
                drop(waiter.start_waiting(&newteam::wait_met));
            }
        }),
    );
    steps.step("settings", Box::new(move || changer.give_settings_aside()));
    steps.step("previews", Box::new(move || previews.sweep()));
    let w = watching;
    steps.step("remotes", Box::new(move || remotes.tick(w())));
    let (r, awake) = (rt.clone(), Mutex::new(None));
    steps.step("awake", Box::new(move || keep_awake(&r, &awake)));
    steps.step(
        "tickets",
        Box::new(move || {
            // no core: nothing is running, and nothing is pruned until one answers
            if let Ok(rows) = team::status(&rt, None) {
                bridge::prune(
                    &rows
                        .iter()
                        .filter(|r| r["state"] == "live")
                        .filter_map(|r| r["address"].as_str().map(String::from))
                        .collect(),
                );
            }
        }),
    );
    (methods, steps, ladder)
}

/// Keep Mac awake (Settings › General): `caffeinate -i` while a team runs. `-w` ties it to the brain, so it never
/// outlives it.
fn keep_awake(rt: &Runtime, held: &Mutex<Option<std::process::Child>>) {
    let running = || team::status(rt, None).is_ok_and(|rows| rows.iter().any(|r| r["state"] == "live"));
    let want = settings::load(None)["keep_awake"] == true && running();
    let mut held = lock(held);
    if held.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some()) {
        *held = None; // it ended by itself
    }
    match (want, held.take()) {
        (true, None) => {
            *held = std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn()
                .ok();
        }
        (false, Some(mut c)) => {
            let _ = c.kill();
            let _ = c.wait();
        }
        (_, keep) => *held = keep,
    }
}

/// One round of the serve tick: plain notifications (only when the app isn't showing its own) and held quiet notes.
fn notify_and_deliver(claude: &Path, codex: &Path, announcing: bool) {
    let now = status::now_utc();
    let agents = crate::ladder::not_staged(status::LIVE.get(claude, codex, now, std::time::Instant::now()).to_vec());
    let st = settings::load(None);
    let paused = crate::model::parse_ts(&st["notify_paused_until"]).is_some_and(|p| p > now);
    if announcing && !paused {
        live::announce(
            &status::owner_queue(&agents, now),
            &status::stalls(&agents, now),
            now,
            None,
            Some(&st["notify"]),
        );
    }
    quiet::deliver(
        &agents,
        Some(now),
        Some(&move |notes: &[Value], why: &str| drop(live::record_delivery(notes, why, Some(now)))),
        Some(&move |notes: &[Value]| drop(live::record_given_up(notes, Some(now)))),
    );
}
