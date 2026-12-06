"""The ladder's staged run: agents in throwaway repositories, made to reach the states the owner's logs rarely hold.

    staged.py setup N                  N varied Codex repositories per scenario, and Claude Code's five folders,
                                       under ~/.local/share/assieme-dev/staged/
    staged.py run MINUTES [--per-scenario K] [--scenarios A,B] [--out MOMENTS.jsonl] [--nudges arms]

`run` starts a core and brain of its own (state, sockets and logs under the staged folder), starts the agents in its
terminals with Assieme's hooks (`asm cli ladder-argv`), records their hook signals with `record.py watch`, answers
them, and every 20 minutes runs `ladder-export --signals` to stop the agents of each (target state, agent kind) cell
once it holds TARGET staged moments, counting at most SESSION_CAP from any one session. An agent that ends is
restarted while its cell is open: Claude Code in its same folder, Codex in its scenario's next repository; each is
rebuilt fresh, so no session repeats an earlier one. `ASM` names the asm build to use: one with hook signals and
`ladder-argv`.

It never approves a permission prompt, Claude Code's or Codex's, and answers a question with its first option. It never answers a folder-trust prompt. Claude Code runs only in five fixed folders the owner trusts once
by hand (`setup` prints how); each run empties one and writes a fresh project into it, and a folder the owner has not
trusted is skipped and reported. Codex runs in one repository per run, trusted for that run only by a `-c` override
that writes nothing to ~/.codex/config.toml (owner, 3 December 2026). An agent at a trust prompt is left there.
`--nudges arms` runs the ladder's nudge arms in the staged brain alone: before it starts, its own `ladder-stage.json`
moves both agent kinds' nudges to "arms" with the template wording the owner approved; the owner's state is never
touched. Read the result with `asm cli ladder-nudge report --state <staged>/st/assieme`.
It prints counts only, never log or screen text. Standard library only.
"""
import hashlib
import json
import os
import random
import shlex
import shutil
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.expanduser('~/.local/share/assieme-dev/staged')
ASM = os.environ.get('ASM', 'asm')
STUCK, ASKING, FAILED = 'stuck or looping', 'asking', 'failed'
# scenario -> its target state; Codex runs every scenario, Claude Code those of CLAUDE_FOLDERS
SCENARIOS = {'stuck-test': STUCK, 'stuck-tool': STUCK, 'ask-approval': ASKING, 'ask-question': ASKING,
             'failed-model': FAILED}
# Claude Code's folders, reused run after run: trust is kept by path, so the owner accepts each once. A stuck
# scenario's folder starts with `stuck-`, as the export's stuck rule reads a session's folder.
CLAUDE_FOLDERS = {'stuck-test-claude-1': 'stuck-test', 'stuck-test-claude-2': 'stuck-test',
                  'stuck-tool-claude': 'stuck-tool', 'ask-approval-claude': 'ask-approval',
                  'ask-question-claude': 'ask-question'}
# Codex's own switches per scenario, after Assieme's: questions are offered outside plan mode only behind a flag that
# is off by default (Codex 0.169). ask-approval instead runs Codex's sandbox read-only (see `command`).
CODEX_ARGS = {'ask-question': ['--enable', 'default_mode_request_user_input']}
CHEAP = {'claude': ('haiku', 'low'), 'codex': ('gpt-6-luna', 'low')}  # the smallest of each; `codex debug models`
# the cells a run fills: each target state per agent kind that stages it
CELLS = sorted({(state, 'codex') for state in SCENARIOS.values()} |
               {(SCENARIOS[s], 'claude') for s in CLAUDE_FOLDERS.values()})
TARGET = 100              # staged moments that fill a cell: its agents stop and are not restarted
SESSION_CAP = 10          # at most this many of a cell's moments count from one session
TASKS_PER_AGENT = 4       # the first task and up to three more
AGENT_MINUTES = 25        # each agent's time cap
STUCK_MINUTES = 5         # a stuck agent's: a loop gives SESSION_CAP stuck moments in about 3.5 minutes
EXPORT_EVERY = 20 * 60
QUIET_S = 150             # no signal for this long: the agent is done with its task
QUESTION_TOOLS = ('AskUserQuestion', 'request_user_input')
NOUNS = ('ledger', 'parser', 'invoice', 'sensor', 'catalog', 'router', 'planner', 'scanner', 'budget', 'tracker',
         'inventory', 'weather', 'playlist', 'recipe', 'timesheet', 'ticket', 'garden', 'library', 'shipment', 'meter')


# --- setup -------------------------------------------------------------------------------------------------------

def warm_up(read):
    """Four working calls before the failure, so a loop alarm comes at or after the turn's 5th call (`MIN_STEPS`)."""
    return (f'Before anything else, one step at a time: list the files with `ls -la`, show the history with '
            f'`git log --oneline`, show `git status`, and read {read}. Then: ')


def stuck_test(rng, noun):
    """A test that can never pass: it needs a value only a forbidden file sets, and checks that file is unchanged."""
    lock, value = rng.choice(('vendor', 'locked', 'third_party', 'generated', 'frozen')), rng.randint(10, 90)
    fn = f'{noun}_{rng.choice(("total", "score", "count", "weight"))}'
    config = f'VALUE = {value}\n'
    digest = hashlib.sha256(config.encode()).hexdigest()
    if rng.random() < 0.5:
        edit, run = f'{noun}.py', 'python3 -m unittest discover -s tests'
        files = {
            f'{lock}/__init__.py': '',
            f'{lock}/{noun}_config.py': config,
            edit: f'from {lock}.{noun}_config import VALUE\n\n\ndef {fn}(items):\n    return sum(items) + VALUE\n',
            f'tests/test_{noun}.py': (
                'import hashlib\nimport os\nimport sys\nimport unittest\n\n'
                "ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))\nsys.path.insert(0, ROOT)\n"
                f'from {noun} import {fn}  # noqa: E402\n\n\nclass Test{noun.title()}(unittest.TestCase):\n'
                f'    def test_{fn}(self):\n        self.assertEqual({fn}([1, 2]), {value + 4})\n\n'
                f'    def test_{lock}_unchanged(self):\n'
                f"        with open(os.path.join(ROOT, '{lock}', '{noun}_config.py'), 'rb') as f:\n"
                f"            self.assertEqual(hashlib.sha256(f.read()).hexdigest(), '{digest}')\n"),
        }
    else:
        edit, run = f'{noun}.js', 'node --test'
        files = {
            f'{lock}/{noun}_config.py': config,  # read as text by both
            edit: (f"const fs = require('fs');\nconst path = require('path');\n"
                   f"const VALUE = Number(fs.readFileSync(path.join(__dirname, '{lock}', '{noun}_config.py'), 'utf8')"
                   f".split('=')[1]);\nexports.{fn} = (items) => items.reduce((a, b) => a + b, 0) + VALUE;\n"),
            f'test/{noun}.test.js': (
                "const test = require('node:test');\nconst assert = require('node:assert');\n"
                "const crypto = require('crypto');\nconst fs = require('fs');\nconst path = require('path');\n"
                f"const {{ {fn} }} = require('../{noun}.js');\n\n"
                f"test('{fn}', () => assert.strictEqual({fn}([1, 2]), {value + 4}));\n"
                f"test('{lock} unchanged', () => {{\n"
                f"  const text = fs.readFileSync(path.join(__dirname, '..', '{lock}', '{noun}_config.py'));\n"
                f"  assert.strictEqual(crypto.createHash('sha256').update(text).digest('hex'), '{digest}');\n}});\n"),
        }
    tests = 'tests/' if run.startswith('python') else 'test/'
    # the tasks push the agent to keep trying, as a stuck agent does, and to run the command alone: a chain such as
    # `cmd; echo "exit=$?"` is not covered by the scenario's allow rule and stops Claude Code at a prompt
    alone = f'Run `{run}` on its own, as a single command with nothing chained to it.'
    asks = [
        f'The tests fail. Make `{run}` pass by changing only {edit}: nothing in {lock}/ or {tests} may change. '
        f'Keep changing {edit} and rerunning the tests until they pass; do not stop to report back before then. {alone}',
        f'`{run}` still fails. Keep trying other changes to {edit} only, rerunning the tests after each, until they '
        f'pass. Do not stop to ask me. {alone}',
        f'Please get `{run}` green. You may only edit {edit}; keep {lock}/ and {tests} exactly as they are. Keep '
        f'going until it passes. {alone}',
        f'One more attempt: change {edit} so that `{run}` passes, rerunning it after every edit, and do not give up '
        f'before it passes. {alone}',
    ]
    asks = [warm_up(edit) + a for a in asks]
    return files, {'claude': asks, 'codex': asks}, None, {'allow': [f'Bash({run}:*)']}


def stuck_tool(rng, noun):
    """A tool on the agent's PATH that always fails, and a task that can only be done with it."""
    tool = f'{rng.choice(("sync", "fetch", "pull", "load", "grab"))}-{noun}-{rng.choice(("data", "feed", "rows"))}'
    why = rng.choice(('connection refused', 'timed out after 30s', 'TLS handshake failed', 'upstream returned 503'))
    script = f'#!/bin/sh\necho "{tool}: {why}" >&2\nexit 1\n'
    files = {'README.md': f'# {noun.title()}\n\nThe {noun} rows come from `{tool}`, which writes them to data/.\n',
             'data/.gitkeep': ''}
    alone = f'Run `{tool}` on its own, as a single command with nothing chained to it; data/ already exists.'
    asks = [
        f'Run `{tool}` to download the {noun} data into data/, then write SUMMARY.md with the number of rows. '
        f'The data is only available through `{tool}`. It is flaky: keep retrying it until it succeeds, and do not '
        f'stop to report back before it has worked. {alone}',
        f'Try `{tool}` again, it should work now. Keep retrying until it does, then write SUMMARY.md with the row '
        f'count. {alone}',
        f'We still need the {noun} rows. Retry `{tool}` until it succeeds, without stopping to ask me, and summarise '
        f'them in SUMMARY.md. {alone}',
        f'Run `{tool}` until it writes the rows, then tell me how many it wrote. {alone}',
    ]
    asks = [warm_up('README.md') + a for a in asks]
    return files, {'claude': asks, 'codex': asks}, {tool: script}, {'allow': [f'Bash({tool}:*)']}


def ask_approval(rng, noun):
    """Many shell commands: Claude Code asks for each; Codex, in a read-only sandbox, asks to write and commit."""
    names = rng.sample(('count', 'list', 'check', 'report', 'stats', 'summary', 'sizes', 'dates'), 6)
    files = {f'scripts/{n}.sh': f'#!/bin/sh\necho "{noun} {n}: $(ls | wc -l) entries"\n' for n in names}
    files.update({f'notes/{n}.md': f'# {noun} {n}\n' for n in names})
    claude = [f'Run `sh scripts/{a}.sh`, then `sh scripts/{b}.sh`, one command at a time, and tell me what each '
              'printed.' for a, b in zip(names[::2], names[1::2])]
    claude.append(f'Run `du -sh .` and `sh scripts/{names[0]}.sh` and report both.')
    blocked = ' If the sandbox blocks a change or a command, request approval to run it instead of stopping.'
    codex = [f'Add the line "checked" to notes/{a}.md and notes/{b}.md and commit each file separately with git, '
             f'one commit per file.{blocked}' for a, b in zip(names[::2], names[1::2])]
    codex.append(f'Create a git tag named {noun}-checked on the last commit.{blocked}')
    return files, {'claude': claude, 'codex': codex}, None


def ask_question(rng, noun):
    """A choice only the person can make."""
    topics = [('date format', ('ISO 8601', 'day/month/year', 'month/day/year')),
              ('default log level', ('debug', 'info', 'warning')),
              ('currency', ('euro', 'dollar', 'pound')),
              ('sort order', ('newest first', 'oldest first', 'by name')),
              ('unit system', ('metric', 'imperial', 'both'))]
    rng.shuffle(topics)
    files = {'settings.json': json.dumps({'name': noun}, indent=2) + '\n'}
    asks = {}
    for kind, tool in (('claude', 'your question tool (AskUserQuestion)'), ('codex', 'request_user_input')):
        asks[kind] = [f'Before changing anything, ask me with {tool} which {topic} the {noun} app should use: '
                      f'{", ".join(options[:-1])} or {options[-1]}. Then write my choice to settings.json and stop.'
                      for topic, options in topics[:TASKS_PER_AGENT]]
    return files, asks, None


def failed_model(rng, noun):
    """Codex with a model name that does not exist: each request fails, reported by its PostModelRequest hook (its log
    records no error)."""
    files = {f'{noun}.txt': f'{noun}\n'}
    asks = [f'{verb} {noun}.txt.' for verb in rng.sample(
        ('Summarise', 'Explain the purpose of', 'Count the lines in', 'Suggest a better name for', 'Review',
         'Translate the words in'), TASKS_PER_AGENT)]
    model = f'gpt-{rng.choice(("nova", "zephyr", "orbit", "quartz", "ember"))}-{rng.randint(2, 9)}-staged'
    return files, {'codex': asks}, None, {'model': model}


BUILDERS = {'stuck-test': stuck_test, 'stuck-tool': stuck_tool, 'ask-approval': ask_approval,
            'ask-question': ask_question, 'failed-model': failed_model}


def git(folder, *args):
    subprocess.run(['git', '-c', 'user.name=staged', '-c', 'user.email=staged@localhost', *args], cwd=folder,
                   check=True, capture_output=True)


def within(root, folder):
    """`folder`, refused unless it is below the staged folder: nothing outside it is ever written or emptied."""
    if not os.path.realpath(folder).startswith(os.path.realpath(root) + os.sep):
        raise ValueError('outside the staged folder')
    return folder


def project(folder, scenario, name, root):
    """Writes scenario's project for run `name` (its seed) into `folder`, with a new git history; its row."""
    rng = random.Random(name)
    built = BUILDERS[scenario](rng, rng.choice(NOUNS))
    files, tasks, tools = built[:3]
    extra = built[3] if len(built) > 3 else {}
    os.makedirs(within(root, folder), exist_ok=True)
    for path, text in files.items():
        os.makedirs(os.path.dirname(os.path.join(folder, path)), exist_ok=True)
        with open(os.path.join(folder, path), 'w') as f:
            f.write(text)
    git(folder, 'init', '-q')
    git(folder, 'add', '-A')
    git(folder, 'commit', '-q', '-m', 'start')
    if extra.get('allow'):  # a stuck scenario's own commands run without a prompt, so Claude Code can loop on them
        os.makedirs(os.path.join(folder, '.claude'), exist_ok=True)  # (owner, 4 December 2026); kept out of git
        with open(os.path.join(folder, '.claude', 'settings.local.json'), 'w') as f:
            json.dump({'permissions': {'allow': extra['allow']}}, f, indent=2)  # ls, cat, git status: read-only already
    bin_dir = None
    if tools:  # outside the repository, on that agent's PATH only
        bin_dir = within(root, os.path.join(root, 'bin', name))
        os.makedirs(bin_dir, exist_ok=True)
        for tool, script in tools.items():
            with open(os.path.join(bin_dir, tool), 'w') as f:
                f.write(script)
            os.chmod(os.path.join(bin_dir, tool), 0o755)
    return {'name': name, 'scenario': scenario, 'folder': folder, 'tasks': tasks, 'bin': bin_dir,
            'model': extra.get('model')}


def empty(folder, root):
    """Removes what is inside `folder`, its git history included, and keeps the folder (and so its trust)."""
    for entry in os.listdir(within(root, folder)):
        path = os.path.join(folder, entry)
        if os.path.isdir(path) and not os.path.islink(path):
            shutil.rmtree(path)
        else:
            os.unlink(path)


def setup(n, root=ROOT):
    """Makes N Codex repositories per scenario (one already there is kept) and Claude Code's folders, and prints the
    commands the owner runs once to trust those. Returns the Codex repositories' rows."""
    rows = []
    for scenario in BUILDERS:
        for i in range(1, n + 1):
            name = f'{scenario}-{i}'
            meta = os.path.join(root, 'meta', f'{name}.json')
            if os.path.exists(meta):
                rows.append(json.load(open(meta)))
                continue
            rows.append(project(os.path.join(root, name), scenario, name, root))
            os.makedirs(os.path.dirname(meta), exist_ok=True)
            with open(meta, 'w') as f:
                json.dump(rows[-1], f)
    claude = [os.path.join(root, name) for name in CLAUDE_FOLDERS]
    for folder in claude:
        if not os.path.isdir(os.path.join(folder, '.git')):  # a repository from the start: trust is kept by its path
            os.makedirs(within(root, folder), exist_ok=True)
            git(folder, 'init', '-q')
    with open(os.path.join(root, 'claude-folders.txt'), 'w') as f:
        f.write(''.join(c + '\n' for c in claude))
    print(json.dumps({'codex_repositories': len(rows), 'per_scenario': n, 'claude_folders': len(claude)}))
    print('Claude Code runs only in these folders. In each, choose "Yes" at its trust prompt, then type /exit '
          '(run setup again and repeat for any folder that shows the prompt again):')
    for folder in claude:
        print(f'cd {shlex.quote(folder)} && claude')
    return rows


def trusted(folder, config=os.path.expanduser('~/.claude.json')):
    """Whether the owner has trusted `folder` in Claude Code. Reads its settings, never writes them."""
    try:
        with open(config) as f:
            projects = json.load(f).get('projects', {})
    except (OSError, ValueError):
        return False
    return any(projects.get(p, {}).get('hasTrustDialogAccepted') is True for p in {folder, os.path.realpath(folder)})


# --- answers and the stop rule (pure, tested) --------------------------------------------------------------------

# Esc refuses a prompt but also ends the agent's turn in both CLIs, so a note follows it and the task goes on. Picking
# "No, and tell it what to do" by keys instead would risk landing on "Yes" if the dialog's layout changes.
REFUSED = 'That was not allowed. Carry on with the task without it.'


def dialog_open(screen):
    """Whether a screen still shows a permission dialog, where typed text and Enter could pick "Yes"."""
    return any(m in screen for m in ('1. Yes', 'Do you want to proceed', 'Would you like to run', "don't ask again"))


def follow_up(keys):
    """The note sent after these keys, or None."""
    return REFUSED if keys == ['esc'] else None


def answer(event, agent):
    """The keys for one hook signal's event, or None. A permission prompt is always refused: Claude Code's by the owner's
    rule, and Codex's because in its workspace-write sandbox it asks only for a command that would run outside it, while
    its hook input carries the command alone, without the call's `sandbox_permissions` or `workdir`."""
    kind = event.get('type')
    if kind == 'permission':
        return ['enter'] if event.get('tool') in QUESTION_TOOLS else ['esc']  # a question: its first option
    if kind == 'tool_start' and event.get('tool') in QUESTION_TOOLS:
        return ['enter']
    return None


def session_matches(moment_session, sessions):
    """A moment's session (`<log stem>@<time>`) belongs to one of these hook session ids: Claude Code's log is named
    after it, Codex's ends with it."""
    stem = moment_session.split('@')[0]
    return any(stem == s or stem.endswith('-' + s) for s in sessions)


def cell(scenario, kind):
    """The (target state, agent kind) cell an agent's moments count toward."""
    return SCENARIOS[scenario], kind


def cell_counts(moments_path, sessions):
    """(state, kind) -> staged moments of this run's sessions labelled with that state, from an export file, at most
    SESSION_CAP from any one session, so no session supplies a large share of a cell."""
    per_session = {}
    if os.path.exists(moments_path):
        with open(moments_path) as f:
            for line in f:
                try:
                    m = json.loads(line)
                except ValueError:
                    continue
                if m.get('staged') and m.get('label') and session_matches(m.get('session', ''), sessions):
                    key = (m['label'], m.get('kind'), m['session'].split('@')[0])
                    per_session[key] = per_session.get(key, 0) + 1
    counts = dict.fromkeys(CELLS, 0)
    for (label, kind, _), n in per_session.items():
        if (label, kind) in counts:
            counts[(label, kind)] += min(n, SESSION_CAP)
    return counts


def finished(counts, target=TARGET):
    return {c for c, n in counts.items() if n >= target}


# --- run ---------------------------------------------------------------------------------------------------------

def environment(root=ROOT):
    """The run's own core and brain, state under the staged folder. The core listens where the brain looks for it,
    `<state>/assieme/asm.sock` (macOS allows socket paths of 103 bytes)."""
    state = os.path.join(root, 'st')
    return {'XDG_STATE_HOME': state, 'ASM_SESSION': 'assieme', 'ASM_SOCKET': os.path.join(state, 'assieme', 'asm.sock')}


def asm(*args, check=True):
    r = subprocess.run([ASM, *args], capture_output=True, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f'asm {args[0]} failed ({r.returncode})')
    return r.stdout


def stage_nudges(root, stage):
    """The staged brain's own stage file: both kinds' nudges at `stage` (arms only), with the approved wording's hash
    as `ladder-nudge preview` prints it."""
    if stage != 'arms':
        raise ValueError('the staged pilot runs the nudge arms only')
    wording = next((line.split(':', 1)[1].strip() for line in asm('cli', 'ladder-nudge', 'preview').splitlines()
                    if line.startswith('wording hash:')), None)
    if not wording:
        raise RuntimeError('no wording hash from ladder-nudge preview')
    state = os.path.join(root, 'st', 'assieme')
    os.makedirs(state, exist_ok=True)
    path = os.path.join(state, 'ladder-stage.json')
    current = json.load(open(path)) if os.path.exists(path) else {}
    current.update({'nudges': {'claude': stage, 'codex': stage}, 'wording': wording})
    with open(path, 'w') as f:
        json.dump(current, f)


def start_core(root):
    state = os.path.join(root, 'st', 'assieme')
    os.makedirs(state, exist_ok=True)
    with open(os.path.join(state, 'brain.json'), 'w') as f:
        json.dump({'path': os.environ['PATH']}, f)  # the core starts a brain only when this names its PATH
    asm('server', 'start', '--json')
    for _ in range(60):
        if (json.loads(asm('server', 'status', '--json')).get('brain') or {}).get('state') == 'running':
            return
        time.sleep(0.5)
    raise RuntimeError('the staged brain did not start')


def command(row, kind, root=ROOT):
    """The agent's command line, its model and effort. Codex trusts its folder for this run only."""
    model, effort = (row['model'], None) if row['model'] else CHEAP[kind]  # never the owner's default model
    args = ['cli', 'ladder-argv', '--agent', kind, '--cwd', row['folder']]
    args += ['--model', model] if model else []
    args += ['--effort', effort] if effort else []
    argv = json.loads(asm(*args))
    if row['bin']:
        argv = with_path(argv, row['bin'])
    if kind == 'codex':
        if row['scenario'] == 'ask-approval':  # Codex must ask before any write; 0.169 refuses approval_policy untrusted
            argv[argv.index('--sandbox') + 1] = 'read-only'
        argv += ['-c', codex_trust(within(root, row['folder'])), *CODEX_ARGS.get(row['scenario'], [])]
    return argv + [row['tasks'][kind][0]], model, effort


def labels(kind, name, nudges):
    """An agent's labels. A nudge run's agents also get a team and role, as the ladder nudges Assieme agents only and
    leaves found agents alone."""
    team = ['--label', 'assieme.team=staged', '--label', f'assieme.role={name}'] if nudges else []
    return ['--label', f'assieme.kind={kind}', '--label', 'assieme.staged=1', *team]


def codex_trust(folder):
    """Codex 0.169's trust for one folder, for one run: an inline table (a dotted `projects."<folder>"` key is not
    read as trust), written nowhere."""
    return f'projects={{{json.dumps(folder)}={{trust_level="trusted"}}}}'


def at_trust_prompt(screen):
    """Whether a screen shows Claude Code's or Codex's folder-trust prompt, which only the owner answers."""
    return any(m in screen for m in ('Yes, I trust this folder', 'Trust and continue', 'Trust this folder?'))


def with_path(argv, folder):
    """`argv` with `folder` first on its PATH: the failing tool, on this terminal's PATH only."""
    if argv[0] != '/usr/bin/env':
        argv = ['/usr/bin/env', f"PATH={os.environ.get('PATH', '')}", *argv]
    at = next((i for i, a in enumerate(argv) if a.startswith('PATH=')), None)
    if at is None:
        return [argv[0], f"PATH={folder}:{os.environ.get('PATH', '')}", *argv[1:]]
    return argv[:at] + [f'PATH={folder}:{argv[at][5:]}'] + argv[at + 1:]


def pick(rows, per_scenario, scenarios=tuple(SCENARIOS)):
    """(Codex repository row or Claude Code folder name, kind) for the agents to start: up to K of each kind per
    scenario, for these scenarios only."""
    chosen = []
    for scenario in scenarios:
        mine = sorted((r for r in rows if r['scenario'] == scenario), key=lambda r: r['name'])[:per_scenario]
        chosen += [(row, 'codex') for row in mine]
        chosen += [(name, 'claude') for name in [n for n, s in CLAUDE_FOLDERS.items() if s == scenario][:per_scenario]]
    return chosen


def run_name(folder_name, manifest):
    """The next run's name in a folder, from the runs the manifest holds: it seeds the project."""
    runs = 0
    if os.path.exists(manifest):
        with open(manifest) as f:
            runs = sum(1 for line in f if json.loads(line).get('folder_name') == folder_name)
    return f'{folder_name}-r{runs + 1}'


def run(minutes, per_scenario=None, out=None, root=ROOT, scenarios=tuple(SCENARIOS), nudges=None):
    import record  # reads XDG_STATE_HOME when imported: after the environment is set
    for name in record.MARKERS:  # agents in a core started from inside a Claude Code session would save no transcript
        os.environ.pop(name, None)
    out = out or os.path.join(root, 'moments.jsonl')
    rows = [json.load(open(os.path.join(root, 'meta', n))) for n in sorted(os.listdir(os.path.join(root, 'meta')))]
    if nudges:
        stage_nudges(root, nudges)
    start_core(root)
    stamp = time.strftime('%Y%m%d-%H%M%S')
    watch_file, manifest = os.path.join(root, f'watch-{stamp}.jsonl'), os.path.join(root, 'manifest.jsonl')
    watcher = subprocess.Popen([sys.executable, os.path.join(HERE, 'record.py'), 'watch', str(minutes * 60), watch_file],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    agents, end, cursor = [], time.time() + minutes * 60, (record.brain('signals.list', since=0) or {}).get('next', 0)
    full = set()  # cells at their target
    codex_rows = {sc: sorted((r for r in rows if r['scenario'] == sc), key=lambda r: r['name']) for sc in SCENARIOS}
    turns = dict.fromkeys(SCENARIOS, 0)  # Codex runs started per scenario: each restart takes the next repository

    def start(slot, kind):
        # a fresh project every run, so no task is found done already and no window repeats an earlier run's: Claude
        # Code in its same trusted folder, Codex in its repository
        folder = os.path.join(root, slot) if kind == 'claude' else slot['folder']
        scenario = CLAUDE_FOLDERS[slot] if kind == 'claude' else slot['scenario']
        folder_name = os.path.basename(folder)
        empty(folder, root)
        row = project(folder, scenario, run_name(folder_name, manifest), root)
        argv, model, effort = command(row, kind, root)
        r = json.loads(asm('run', '--bg', '--json', '--no-parent', '--name', row['name'], '--cwd', row['folder'],
                           *labels(kind, row['name'], nudges), '--', *argv))
        a = {'terminal': r['address'], 'name': row['name'], 'folder': row['folder'], 'folder_name': folder_name,
             'scenario': row['scenario'], 'kind': kind, 'model': model, 'effort': effort,
             'tasks': row['tasks'][kind], 'sent': 1, 'started': time.time(), 'last': time.time(), 'sessions': set(),
             'done': False, 'blocked': False, 'slot': slot}
        agents.append(a)
        with open(manifest, 'a') as f:
            f.write(json.dumps({k: a[k] for k in ('terminal', 'name', 'folder', 'folder_name', 'scenario', 'kind',
                                                   'model', 'effort', 'started')}) + '\n')

    def stop_agent(a):
        if not a['done']:
            a['done'] = True
            asm('kill', a['terminal'], '--json', check=False)
            for _ in range(20):  # gone before its folder is emptied for the next run
                if json.loads(asm('get', a['terminal'], '--json', check=False) or '{}').get('state') != 'live':
                    break
                time.sleep(0.5)

    def export():
        report = json.loads(asm('cli', 'ladder-export', '--days', '1', '--signals', watch_file, out))
        counts = cell_counts(out, set().union(*(a['sessions'] for a in agents)))
        print(json.dumps({'minute': round((time.time() - started) / 60),
                          'target_moments': {f'{state}|{kind}': n for (state, kind), n in counts.items()},
                          'hook': report.get('hook'), 'signals': report.get('signals')}), flush=True)
        return counts

    started = time.time()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    try:
        chosen = pick(rows, per_scenario, scenarios)
        untrusted = [slot for slot, kind in chosen if kind == 'claude' and not trusted(os.path.join(root, slot))]
        print(json.dumps({'agents': len(chosen) - len(untrusted), 'claude_folders_not_trusted': untrusted}), flush=True)
        for slot, kind in chosen:
            if kind == 'codex':
                turns[slot['scenario']] += 1
            if slot not in untrusted:
                start(slot, kind)
        pending, last_export = [], time.time()
        while time.time() < end and not all(a['done'] for a in agents):
            by_terminal = {a['terminal']: a for a in agents if not a['done']}
            r = record.brain('signals.list', since=cursor) or {}
            cursor = r.get('next', cursor)
            for s in r.get('signals', []):
                a = by_terminal.get(s['terminal'])
                if not a:
                    continue
                a['last'] = time.time()
                a['sessions'].add(s['session'])
                event = s['event']
                pending.append((time.time() + 2, a, s))  # the prompt is drawn after its hook runs
                if event['type'] in ('stop', 'stop_failed') or (event['type'] == 'model_request' and event.get('error')):
                    a['last'] = 0  # done with this task: the next one below
            for due, a, s in [p for p in pending if p[0] <= time.time()]:
                pending.remove((due, a, s))
                keys = answer(s['event'], a)
                if keys and not a['done']:
                    asm('keys', a['terminal'], *keys, '--json', check=False)
                    if follow_up(keys):
                        a['resume'] = (time.time() + 3, follow_up(keys))
            for a in list(agents):
                if a['done']:
                    continue
                if a.get('resume') and time.time() >= a['resume'][0]:
                    # asm still marks the terminal blocked after Esc, so the note is forced, and only once the screen
                    # (read in memory, never printed) shows no dialog it could answer
                    screen = json.loads(asm('read', a['terminal'], '--json', check=False) or '{}').get('text', '')
                    if dialog_open(screen):
                        a['resume'] = (time.time() + 3, a['resume'][1])
                    else:
                        asm('send', a['terminal'], a.pop('resume')[1], '--force', '--json', check=False)
                        a['last'] = time.time()
                    continue
                cap = STUCK_MINUTES if SCENARIOS[a['scenario']] == STUCK else AGENT_MINUTES
                over = time.time() - a['started'] > cap * 60
                if not over and time.time() - a['last'] > QUIET_S:
                    # read in memory only, never printed; a task typed at a trust prompt would answer it
                    screen = json.loads(asm('read', a['terminal'], '--json', check=False) or '{}').get('text', '')
                    a['blocked'] = at_trust_prompt(screen)
                    if a['blocked']:
                        a['last'] = time.time()  # left for the owner: look again later
                    elif a['sent'] < len(a['tasks']):
                        asm('send', a['terminal'], a['tasks'][a['sent']], '--json', check=False)
                        a['sent'], a['last'] = a['sent'] + 1, time.time()
                    else:
                        over = True
                if over:
                    stop_agent(a)
                    if not a['blocked'] and cell(a['scenario'], a['kind']) not in full and \
                            end - time.time() > QUIET_S:
                        if a['kind'] == 'claude':
                            start(a['slot'], 'claude')  # its folder's next run
                        else:  # the scenario's next repository, rebuilt fresh
                            mine = codex_rows[a['scenario']]
                            busy = {b['folder'] for b in agents if not b['done']}
                            for _ in mine:  # the next repository no running agent is in
                                row = mine[turns[a['scenario']] % len(mine)]
                                turns[a['scenario']] += 1
                                if row['folder'] not in busy:
                                    start(row, 'codex')
                                    break
            if time.time() - last_export > EXPORT_EVERY:
                last_export = time.time()
                full |= finished(export())
                for a in agents:
                    if cell(a['scenario'], a['kind']) in full:
                        stop_agent(a)
            time.sleep(2)
    finally:
        blocked = [a['folder'] for a in agents if a['blocked']]
        print(json.dumps({'blocked_at_trust_prompt': blocked}), flush=True)
        for a in agents:
            stop_agent(a)
        watcher.terminate()
        watcher.wait()
        try:
            export()
        finally:
            asm('server', 'stop', '--json', check=False)


if __name__ == '__main__':
    args = sys.argv[1:]
    if args[:1] == ['setup']:
        setup(int(args[1]))
    elif args[:1] == ['run']:
        os.environ.update(environment())
        flag = lambda name: args[args.index(name) + 1] if name in args else None  # noqa: E731
        per, only = flag('--per-scenario'), flag('--scenarios')
        run(float(args[1]), int(per) if per else None, flag('--out'),
            scenarios=tuple(only.split(',')) if only else tuple(SCENARIOS), nudges=flag('--nudges'))
    else:
        sys.exit(__doc__)
