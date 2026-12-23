# /// script
# requires-python = ">=3.11"
# dependencies = ["scikit-learn>=1.5", "statsmodels>=0.14", "pyarrow>=15"]
# ///
"""The intelligence ladder's groundwork, from a `record.py watch` recording (WATCH.jsonl) and the moments
`asm cli ladder-export` reads from past agent logs (MOMENTS.jsonl). A row's `text` is a terminal screen from a
recording, or a transcript window from the export.

    ladder.py coverage WATCH                       how much running time the hooks label exactly, per agent
    ladder.py claude-label WATCH OUT [LIMIT]       Claude's candidate states for the screens hooks cannot label
        [--moments MOMENTS]                        and for the exported moments no logged fact labels
    ladder.py check OUT [TESTSET_DIR]              Claude labels a sample of the frozen set's fact-labelled moments,
                                                   blind, and is compared with the facts, cell by cell
    ladder.py testset WATCH CLAUDE_LABELS CHECK [OUT_DIR]
                                                   freeze the test set, split by whole session in time order;
                                                   Claude's labels of a cell CHECK fails leave training
        [--moments MOMENTS]                        with the labelled exported moments; staged ones train only
        [--public PUBLIC]                          other people's exported moments: train, or a test slice of
                                                   their own (test-public.jsonl), never calibrate
    ladder.py swe-chat-outcomes SESSIONS_PARQUET OUT
                                                   each public Claude Code or Codex session's outcome from its commit
                                                   record: as_is, changed or not_committed
"""
import bisect
import collections
import datetime as dt
import hashlib
import json
import math
import os
import sys

import record

STATES = ('working', 'asking', 'at a limit', 'failed', 'idle', 'stuck or looping')
FRESH_WINDOW = 10   # seconds after a hook's event in which its screen counts as labelled exactly
SAMPLE_EVERY = 5    # record.py's interval, seconds
SESSION_GAP = 300   # seconds an address may be missing before its next sample starts a new session
SIGNAL_MATCH_MS = 2000
MIN_TRAIN, MIN_CALIB, MIN_TEST = 100, 100, 30  # per cell (state x agent kind)
KEYS = {**dict(zip('waleis', STATES)), 'u': 'unsure'}
STATE_OF = {'working': 'working', 'blocked': 'asking', 'idle': 'idle'}  # today's hook words
SPLIT = (0.6, 0.2, 0.2)  # oldest sessions train, next calibrate, newest test
SPLITS = ('train', 'calibrate', 'test')
TESTSET_DIR = os.path.join(record.STATE, 'ladder', 'testset')  # the brain's data folder
STAGED_DIR = os.path.join(record.HOME, '.local/share/assieme-dev/staged', '')  # as in moments.rs
# The hook event behind each word, as launch.rs installs them. Other kinds' events are prefixed, so no DELAY matches.
_OURS = {'working': 'UserPromptSubmit', 'blocked': 'PermissionRequest', 'idle': 'Stop'}
EVENT_OF = {
    'claude': _OURS,
    'codex': _OURS,
    'gemini': {'working': 'gemini:BeforeAgent', 'blocked': 'gemini:Notification/ToolPermission', 'idle': 'gemini:AfterAgent'},
    'opencode': {'working': 'opencode:session.status', 'blocked': 'opencode:permission.asked', 'idle': 'opencode:session.idle'},
    'cursor': {'working': 'cursor:beforeSubmitPrompt', 'idle': 'cursor:stop'},
    'antigravity': {'working': 'antigravity:PreInvocation', 'idle': 'antigravity:Stop'},
}
# Seconds between a hook's event and the screen that explains it. A kind's event with no entry has no measured delay.
DELAY = {'UserPromptSubmit': 0, 'PermissionRequest': 0, 'Stop': 0, 'permission_prompt': 6, 'idle_prompt': 60}
# The part 1 signal types that confirm each of today's words.
WORD_SIGNALS = {'working': {'prompt'}, 'blocked': {'permission', 'notification'},
                'idle': {'stop', 'session_start', 'notification'}}


def jsonl(path):
    if not os.path.exists(path):
        return []
    with open(path) as f:
        return [json.loads(l) for l in f]


def text_id(text):
    return hashlib.sha1(text.encode()).hexdigest()[:10]


def word_of(status):
    return status.get('state') if isinstance(status, dict) else status


def signals_by_terminal(rs):
    found = collections.defaultdict(list)
    for r in rs:
        for s in r.get('signals') or []:
            found[s['terminal']].append(s)
    for ss in found.values():
        ss.sort(key=lambda s: s['at_ms'])
    return found


def confirm(rs):
    """Copies of the rows in which a Claude Code or Codex state word no socket signal confirms is dropped.

    The word comes from text in the terminal's output, which an agent can print; a signal cannot be printed. A word
    that a Notification set also gets that notification's type as its event. Rows recorded before part 1 (no
    `signals` key) keep their words.
    """
    signals = signals_by_terminal(rs)
    times = {a: [s['at_ms'] for s in ss] for a, ss in signals.items()}

    def checked(t):
        word, at = word_of(t['status']), t['status_ms']
        if t['kind'] not in ('claude', 'codex') or word is None:
            return t
        if at is None:
            return {**t, 'status': None}
        ss, ts = signals.get(t['address'], []), times.get(t['address'], [])
        near = [s for s in ss[bisect.bisect_left(ts, at - SIGNAL_MATCH_MS):bisect.bisect_right(ts, at + SIGNAL_MATCH_MS)]
                if s['event']['type'] in WORD_SIGNALS.get(word, ())]
        if not near:
            return {**t, 'status': None}
        before = [s for s in near if s['at_ms'] <= at]  # the latest of these is the hook that set the word
        if t['kind'] == 'claude' and before and before[-1]['event']['type'] == 'notification':
            return {**t, 'status': {'state': word, 'event': before[-1]['event']['kind']}}
        return t

    return [{**r, 'terminals': [checked(t) for t in r['terminals']]} if 'signals' in r else r for r in rs]


def hook_label(status, kind):
    """(state, delay in seconds) when a timed hook event set this status, else None."""
    word = word_of(status)
    state = STATE_OF.get(word, word)
    event = (status.get('event') if isinstance(status, dict) else None) or EVENT_OF.get(kind, {}).get(word)
    if kind not in EVENT_OF or state not in STATES or event not in DELAY:
        return None
    return state, DELAY[event]


def takeovers(ss):
    """[(at_ms, session)]: when each session became the terminal's own, from its signals in time order. A new session
    takes over only with a prompt after which the old one is never heard from again: Codex's background memory agent
    signals from the same terminal under its own id while the agent it serves goes on."""
    last = {s['session']: s['at_ms'] for s in ss}
    prompts = [s for s in ss if s['event']['type'] == 'prompt']
    out = [(ss[0]['at_ms'], (prompts or ss)[0]['session'])]
    for s in prompts:
        if s['session'] != out[-1][1] and last[out[-1][1]] < s['at_ms']:
            out.append((s['at_ms'], s['session']))
    return out


def session_ids(rs):
    """(address, sample t) -> "address@start". The agent's own session id from the signals (see `takeovers`) splits
    and joins sessions; without one, a gap longer than SESSION_GAP starts a new one."""
    samples = collections.defaultdict(list)
    for r in rs:
        for t in r['terminals']:
            samples[t['address']].append(r['t'])
    signals = signals_by_terminal(rs)
    out, named = {}, {}
    for address, ts in samples.items():
        ts.sort()
        runs = [[ts[0]]]
        for t in ts[1:]:
            if t - runs[-1][-1] > SESSION_GAP:
                runs.append([])
            runs[-1].append(t)
        for run in runs:
            near = [s for s in signals.get(address, [])
                    if s.get('session') and (run[0] - SESSION_GAP) * 1000 <= s['at_ms'] <= run[-1] * 1000]
            owners = takeovers(near) if near else []
            at = [a for a, _ in owners]
            for t in run:
                if owners:
                    key = owners[max(bisect.bisect_right(at, t * 1000) - 1, 0)][1]
                    out[(address, t)] = named.setdefault(key, f'{address}@{int(t)}')
                else:
                    out[(address, t)] = f'{address}@{int(run[0])}'
    return out


def versions_of(row, kind):
    return (row.get('versions') or {}).get(kind)


def staged(term):
    """A watched terminal of the staged run: its screens train only."""
    return (term.get('cwd') or '').startswith(STAGED_DIR)


def events(rs):
    """One example row per hook event, with the screen sampled nearest the event time minus its delay."""
    rs = confirm(rs)
    sessions = session_ids(rs)
    samples = collections.defaultdict(list)
    for r in sorted(rs, key=lambda r: r['t']):
        for t in r['terminals']:
            samples[t['address']].append((r['t'], r, t))
    times = {a: [s[0] for s in ss] for a, ss in samples.items()}
    out, done = [], set()
    for r in rs:
        for t in r['terminals']:
            key = (t['address'], t['status_ms'])
            found = hook_label(t['status'], t['kind'])
            if not found or not t['status_ms'] or key in done:
                continue
            done.add(key)
            state, delay = found
            at = t['status_ms'] / 1000 - delay
            i = bisect.bisect_left(times[t['address']], at)
            when, sample, shown = min(samples[t['address']][max(i - 1, 0):i + 1], key=lambda s: abs(s[0] - at))
            if abs(when - at) <= SAMPLE_EVERY:
                out.append({'id': text_id(shown['screen']), 'kind': t['kind'], 'session': sessions[(t['address'], when)],
                            't': when, 'text': shown['screen'], 'label': state, 'candidates': [state],
                            'source': 'hook', 'version': versions_of(sample, t['kind']), 'staged': staged(shown),
                            'screen': True})
    return out


def fresh(term, t):
    """The sample at t is within FRESH_WINDOW of the timed hook event that set the status."""
    return (hook_label(term['status'], term['kind']) is not None and term['status_ms'] is not None
            and 0 <= t - term['status_ms'] / 1000 <= FRESH_WINDOW)


def coverage_table(rs):
    agents, kinds = {}, {}
    outside = {'samples': 0, 'total': 0, 'kinds': collections.Counter()}
    for r in confirm(rs):
        for t in r['terminals']:
            agent = agents.setdefault(t['address'], {'kind': t['kind'], 'fresh': 0, 'samples': 0})
            kind = kinds.setdefault(t['kind'], {'fresh': 0, 'samples': 0})
            for count in (agent, kind):
                count['samples'] += 1
                count['fresh'] += fresh(t, r['t'])
        outside['samples'] += max(r['agent_processes'] - len(r['terminals']), 0)
        outside['total'] += r['agent_processes']
        ours = collections.Counter(t['kind'] for t in r['terminals'])
        for k, n in r.get('agent_kinds', {}).items():
            if n > ours[k]:
                outside['kinds'][k] += n - ours[k]
    outside['kinds'] = dict(outside['kinds'])
    return {'agents': agents, 'kinds': kinds, 'outside': outside}


def coverage(path):
    c = coverage_table(jsonl(path))

    def said(kind, n):
        if kind not in ('claude', 'codex'):
            return f"{n['fresh']}/{n['samples']} samples: its hooks are not timed, so Claude labels its screens"
        return f"{n['fresh']}/{n['samples']} samples within {FRESH_WINDOW} s of a hook = {n['fresh'] / n['samples']:.0%}"

    for address, n in c['agents'].items():
        print(f"{address} ({n['kind']}) {said(n['kind'], n)}")
    for kind, n in c['kinds'].items():
        print(f'{kind}: {said(kind, n)}')
    o = c['outside']
    print(f"agent processes started outside Assieme: {o['samples']}/{o['total']} samples = "
          f"{o['samples'] / max(o['total'], 1):.0%} (no hook reaches the brain)")
    for kind, n in o['kinds'].items():
        print(f'  {kind} outside Assieme: {n} samples')


def split_sessions(starts):
    """Session -> split, whole sessions in time order."""
    ordered = sorted(starts, key=lambda s: (starts[s], s))
    train, calibrate = (math.floor(round(sum(SPLIT[:i]) * len(ordered), 9)) for i in (1, 2))
    return {s: SPLITS[(i >= train) + (i >= calibrate)] for i, s in enumerate(ordered)}


def cell_counts(splits):
    kinds = sorted({r['kind'] for rs in splits.values() for r in rs})
    counts = {name: {f'{s}|{k}': 0 for s in STATES for k in kinds} for name in splits}
    for name, rs in splits.items():
        for r in rs:
            if r['label']:
                counts[name][f"{r['label']}|{r['kind']}"] += 1
    return counts


def short_cells(counts):
    """Cells below a minimum: they always go to the person and are left out of pass targets."""
    needed = dict(zip(SPLITS, (MIN_TRAIN, MIN_CALIB, MIN_TEST)))
    return sorted({cell for name in SPLITS for cell in counts[name]
                   if any(counts[n].get(cell, 0) < needed[n] for n in SPLITS)})


def sha256(path):
    with open(path, 'rb') as f:
        return hashlib.sha256(f.read()).hexdigest()


def testset(watch, claude_labels, checks, out=TESTSET_DIR, moments=None, pools=None, public=None):
    if os.path.isdir(out) and os.listdir(out):
        sys.exit(f'{out} is frozen; delete it by hand to rebuild')
    if not os.path.isfile(watch):
        sys.exit(f'no recording at {watch}')
    if moments and not os.path.isfile(moments):
        sys.exit(f'no moments at {moments}')
    # labelled moments, and a real loop's unscored ones (no label, both candidates); the rest wait for claude-label
    logged = [r for r in jsonl(moments) if r['label'] or len(r['candidates']) > 1] if moments else []
    # other people's logs, labelled from facts: they train or test in a slice of their own, never calibrate, since
    # calibration's thresholds hold only for moments like the owner's (owner, 4 December 2026)
    logged += [{**r, 'public': True} for r in jsonl(public) if r['label']] if public else []
    import labelling  # it imports this module
    # a cell that fails the fact check loses Claude's labels: a sure one in it, or an unsure one that could be in it
    check = labelling.report(jsonl(checks))
    failing = set(check['failing'])
    labelled = [r for r in jsonl(claude_labels) if not any(f"{c}|{r['kind']}" in failing for c in r['candidates'])]
    claude_left_out = len(jsonl(claude_labels)) - len(labelled)
    rank = {'hook': 0, 'log': 0, 'claude': 1}
    best = {}  # one row per text across the whole set, so no text sits in two splits
    keys = ('id', 'kind', 'session', 't', 'text', 'label', 'candidates', 'source', 'version')
    for r in sorted(events(jsonl(watch)) + logged + labelled, key=lambda r: (rank[r['source']], r['t'])):
        best.setdefault(r['id'], {**{k: r[k] for k in keys}, 'subagent': r.get('subagent', False),
                                  'staged': r.get('staged', False), 'public': r.get('public', False),
                                  'screen': r.get('screen', False)})
    # staged moments train only, and are left out of the split so they never move a real session's pool. Each agent
    # kind splits on its own, so a kind whose sessions are all recent still gets training examples.
    starts = collections.defaultdict(dict)
    for r in best.values():
        if not r['staged']:
            starts[(r['kind'], r['public'])][r['session']] = float(r['session'].rsplit('@', 1)[1])
    # a session keeps the pool it was first given, in a file beside the set so deleting the set to rebuild keeps it;
    # sessions new to this build split among themselves
    pools = pools or os.path.join(os.path.dirname(os.path.abspath(out)), 'pools.json')
    split = json.load(open(pools)) if os.path.isfile(pools) else {}
    split.update({s: pool for kind in starts.values()
                  for s, pool in split_sessions({s: t for s, t in kind.items() if s not in split}).items()})
    files = {name: [] for name in (*SPLITS, 'test-public', 'unsure', 'finished-work')}
    unscored = {'train': 0, 'left_out': 0}
    for r in sorted(best.values(), key=lambda r: (r['t'], r['id'])):
        name = 'train' if r['staged'] else split[r['session']]
        if r['public']:
            name = 'test-public' if name == 'test' else 'train'
        # a loop the log could not settle trains through its candidates only, never calibrates or tests
        if r['source'] != 'claude' and r['label'] is None:
            unscored['train' if name == 'train' else 'left_out'] += 1
            if name != 'train':
                continue
        # calibration and test rest on log and hook labels only: Claude would be grading its own labels
        if name in ('calibrate', 'test', 'test-public') and r['source'] == 'claude' and r['label'] is not None:
            continue
        if r['label'] is None and name != 'train':  # training uses the candidates of an unsure row
            if name == 'calibrate':
                continue
            name = 'unsure'
        files[name].append(r)
    os.makedirs(out, exist_ok=True)
    with open(pools, 'w') as f:
        json.dump(split, f)
    hashes = {}
    for name, rs in files.items():
        path = os.path.join(out, f'{name}.jsonl')
        with open(path, 'w') as f:
            f.writelines(json.dumps(r) + '\n' for r in rs)
        hashes[f'{name}.jsonl'] = sha256(path)
    counts = cell_counts({name: files[name] for name in (*SPLITS, 'test-public')})
    manifest = {
        'built': dt.datetime.now(dt.timezone.utc).isoformat(timespec='seconds'),
        'inputs': {p: sha256(p) for p in (watch, claude_labels, checks, moments, public) if p and os.path.isfile(p)},
        'constants': {'FRESH_WINDOW': FRESH_WINDOW, 'SESSION_GAP': SESSION_GAP, 'SPLIT': list(SPLIT),
                      'MIN_TRAIN': MIN_TRAIN, 'MIN_CALIB': MIN_CALIB, 'MIN_TEST': MIN_TEST},
        'files': hashes, 'counts': counts, 'short_cells': short_cells(counts), 'unscored': unscored,
        'fact_check': {cell: c['verdict'] for cell, c in check['cells'].items()}, 'claude_left_out': claude_left_out,
        'finished_work': 'not built yet: needs review and test-run outcomes, added by a later ladder part'}
    with open(os.path.join(out, 'manifest.json'), 'w') as f:
        json.dump(manifest, f, indent=2)
    print(f"{'cell':32}" + ''.join(f'{name:>10}' for name in SPLITS))
    for cell in counts['train']:
        print(f'{cell:32}' + ''.join(f'{counts[name][cell]:>10}' for name in SPLITS))
    print(f"unsure test moments: {len(files['unsure'])}")
    print(f"unscored loop moments: {unscored['train']} train, {unscored['left_out']} left out of calibrate and test")
    print(f"Claude's labels left out by the fact check: {claude_left_out} ({', '.join(failing) or 'no cell fails'})")
    print('below the minimums, so they always go to you:', ', '.join(manifest['short_cells']) or 'none')
    return manifest


def swe_chat_outcomes(rows):
    """{session: transcript stem, label} per Claude Code or Codex session whose commit record settles its outcome: the
    agent's lines kept as they were, changed by a person, or edits that were never committed."""
    for r in rows:
        if r['agent'] not in ('Claude Code', 'Codex'):
            continue
        agent, human = r['agent_lines'], (r['human_modified'], r['human_removed'])
        if agent is not None and agent > 0 and None not in human:
            label = 'changed' if sum(human) > 0 else 'as_is'
        elif r['total_committed'] == 0 and (r['files_touched_count'] or 0) > 0:
            label = 'not_committed'
        else:
            continue
        yield {'session': os.path.splitext(os.path.basename(r['transcript_path']))[0], 'label': label}


def write_outcomes(sessions, out):
    import pyarrow.parquet as pq
    columns = ['transcript_path', 'agent', 'agent_lines', 'human_modified', 'human_removed', 'total_committed',
               'files_touched_count']
    rows = list(swe_chat_outcomes(pq.read_table(sessions, columns=columns).to_pylist()))
    with open(out, 'w') as f:
        f.writelines(json.dumps(r) + '\n' for r in rows)
    for label, n in sorted(collections.Counter(r['label'] for r in rows).items()):
        print(f'{label}: {n}')


def main(argv):
    import labelling  # it imports this module
    os.umask(0o077)  # every file written holds agents' log text: the owner's only
    command, args, named = argv[0], list(argv[1:]), {}
    for flag in ('--moments', '--public'):
        if flag in args:
            i = args.index(flag)
            named[flag[2:]] = args[i + 1]
            del args[i:i + 2]
    {'coverage': coverage, 'testset': testset, 'claude-label': labelling.claude_label,
     'check': labelling.check, 'swe-chat-outcomes': write_outcomes}[command](*args, **named)


if __name__ == '__main__':
    main(sys.argv[1:])
