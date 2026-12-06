"""The stuck model's data side: session groups, the volume gate (and, later, cross-fitting and export).

    stuck.py groups STRETCHES [--test-public PATH] [--state DIR]

Prints counts only. Exits 3 when no agent kind passes the volume gate. Standard library only here.
"""
import argparse
import hashlib
import json
import os
import sys

STATE = os.path.expanduser('~/.local/state/assieme/ladder/stuck')
TEST_PUBLIC = os.path.expanduser('~/.local/state/assieme/ladder/testset/test-public.jsonl')
SALT = 'assieme-stuck-groups-1'


def _h(session):
    return int(hashlib.sha256((SALT + session).encode()).hexdigest(), 16)


def groups(rows, test_public_sessions, k=5):
    """session -> "0".."k-1" or "final". Staged rows are ignored (ruling R4)."""
    rows = [r for r in rows if not r['staged']]
    out = {r['session']: 'final' for r in rows if r['session'] in test_public_sessions}
    stuck = {}  # kind -> sessions with a stuck stretch
    for r in rows:
        if r['label'] == 'stuck' and r['session'] not in out:
            stuck.setdefault(r['kind'], set()).add(r['session'])
    for sessions in stuck.values():
        for i, s in enumerate(sorted(sessions, key=lambda s: (_h(s), s))):
            out[s] = str(i % k)
    for r in rows:
        out.setdefault(r['session'], str(_h(r['session']) % k))
    return out


def gate(rows, groups, min_sessions=30):
    """Per kind, over cross-fitted sessions only (groups 0..k-1, not final, not staged)."""
    out = {}
    seen = {}
    for r in rows:
        if r['staged'] or groups.get(r['session'], 'final') == 'final':
            continue
        g = out.setdefault(r['kind'], {'stuck_sessions': 0, 'false_alarm_sessions': 0, 'stretches': 0, 'unscored': 0})
        g['stretches'] += 1
        g['unscored'] += r['label'] is None
        key = (r['kind'], r['session'], r['label'])
        if r['label'] in ('stuck', 'false alarm') and key not in seen:
            seen[key] = 1
            g['stuck_sessions' if r['label'] == 'stuck' else 'false_alarm_sessions'] += 1
    for g in out.values():
        g['passes'] = g['stuck_sessions'] >= min_sessions and g['false_alarm_sessions'] >= min_sessions
    return out


def read_rows(path):
    with open(path) as f:
        return [json.loads(line) for line in f if line.strip()]


def test_public_sessions(path):
    """Only the `session` of each line; the file is large, so one line at a time."""
    found = set()
    with open(path) as f:
        for line in f:
            found.add(json.loads(line)['session'])
    return found


def write_private(state, name, data):
    os.makedirs(state, mode=0o700, exist_ok=True)
    os.chmod(state, 0o700)
    path = os.path.join(state, name)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, 'w') as f:
        json.dump(data, f)
    os.chmod(path, 0o600)


def main(argv):
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest='cmd', required=True)
    g = sub.add_parser('groups')
    g.add_argument('stretches')
    g.add_argument('--test-public', default=TEST_PUBLIC)
    g.add_argument('--state', default=STATE)
    a = p.parse_args(argv)
    rows = read_rows(a.stretches)
    grp = groups(rows, test_public_sessions(a.test_public))
    gt = gate(rows, grp)
    write_private(a.state, 'groups.json', {'groups': grp, 'gate': gt})
    live = [r for r in rows if not r['staged']]
    for kind, c in sorted(gt.items()):
        print(f"{kind}: stuck sessions {c['stuck_sessions']}, false-alarm sessions {c['false_alarm_sessions']}, "
              f"stretches {c['stretches']}, unscored {c['unscored']}, passes {c['passes']}")
    for name in ['0', '1', '2', '3', '4', 'final']:
        mine = [r for r in live if grp[r['session']] == name]
        cells = {}
        for r in mine:
            cells[(r['kind'], r['label'] or 'unscored')] = cells.get((r['kind'], r['label'] or 'unscored'), 0) + 1
        print(f"group {name}: {len({r['session'] for r in mine})} sessions, {len(mine)} stretches, "
              + ', '.join(f'{k} {l} {n}' for (k, l), n in sorted(cells.items())))
    return 0 if any(c['passes'] for c in gt.values()) else 3


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
