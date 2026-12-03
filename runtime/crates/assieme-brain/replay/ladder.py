# /// script
# requires-python = ">=3.11"
# dependencies = ["scikit-learn>=1.5", "statsmodels>=0.14"]
# ///
"""The intelligence ladder's groundwork, from a `record.py watch` recording (WATCH.jsonl).

    ladder.py coverage WATCH.jsonl        how much running time the hooks label exactly, per agent kind
"""
import bisect
import collections
import hashlib
import json
import os
import sys

STATES = ('working', 'asking', 'at a limit', 'failed', 'idle', 'stuck or looping')
FRESH_WINDOW = 10   # seconds after a hook's event in which its screen counts as labelled exactly
SAMPLE_EVERY = 5    # record.py's interval, seconds
SESSION_GAP = 300   # seconds an address may be missing before its next sample starts a new session
SIGNAL_MATCH_MS = 2000
MIN_TRAIN, MIN_CALIB, MIN_TEST = 100, 100, 30  # per cell (state x agent kind)
KEYS = {**dict(zip('waleis', STATES)), 'u': 'unsure'}
STATE_OF = {'working': 'working', 'blocked': 'asking', 'idle': 'idle'}  # today's hook words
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


def screen_id(screen):
    return hashlib.sha1(screen.encode()).hexdigest()[:10]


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


def session_ids(rs):
    """(address, sample t) -> "address@start". The agent's own session id from the signals splits and joins sessions;
    without one, a gap longer than SESSION_GAP starts a new one."""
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
            at = [s['at_ms'] for s in near]
            for t in run:
                if near:
                    key = near[max(bisect.bisect_right(at, t * 1000) - 1, 0)]['session']
                    out[(address, t)] = named.setdefault(key, f'{address}@{int(t)}')
                else:
                    out[(address, t)] = f'{address}@{int(run[0])}'
    return out


def versions_of(row, kind):
    return (row.get('versions') or {}).get(kind)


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
                out.append({'id': screen_id(shown['screen']), 'kind': t['kind'], 'session': sessions[(t['address'], when)],
                            't': when, 'screen': shown['screen'], 'label': state, 'candidates': [state],
                            'source': 'hook', 'version': versions_of(sample, t['kind'])})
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


if __name__ == '__main__':
    import labelling  # it imports this module
    {'coverage': coverage, 'claude-label': labelling.claude_label, 'check': labelling.check,
     'hand-label': lambda labels, out: labelling.check(labels, out, only_unsure=True)}[sys.argv[1]](*sys.argv[2:])
