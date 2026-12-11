"""Cross-fitted training files for the state reader (ladder part 8).

folds <export dir> --groups <groups.json> --out <dir>: fold-<g>/train.jsonl and eval.jsonl for g in 0..4, and
final/train.jsonl. Every training file leaves out the sessions of its held-out group and of test-public.jsonl.
Prints counts only."""
import argparse
import hashlib
import json
import os
import sys

import stuck

CODES = {'stuck': ' stuck', 'progress': ' progress'}  # as LABELS in src/ladder/reader.rs
PER_STUCK = 4


def _key(r):
    return hashlib.sha256((r['session'] + '\0' + r['prompt']).encode()).hexdigest()


def downsample(rows):
    """All stuck rows, and at most PER_STUCK progress rows per stuck row, picked by hash of (session, prompt)."""
    stuck_rows = [r for r in rows if r['label'] == 'stuck']
    progress = sorted((r for r in rows if r['label'] != 'stuck'), key=_key)
    return stuck_rows + progress[:PER_STUCK * len(stuck_rows)]


def _window(prompt):
    """The text between the window markers (OPEN/CLOSE in src/ladder/reader.rs); the whole prompt if there are none."""
    a, b = prompt.find('<<<WINDOW\n'), prompt.rfind('\nWINDOW>>>')
    return prompt[a + 10:b] if 0 <= a < b else prompt


def folds(export, groups_path, out, test_public=None):
    """`test_public` None: the default file, and no test-public sessions while it does not exist yet; a file named
    on purpose must exist."""
    with open(groups_path) as f:
        meta = json.load(f)
    groups = meta['groups']
    if test_public is None and not os.path.exists(stuck.TEST_PUBLIC):
        final = set()
    else:
        final = stuck.test_public_sessions(test_public or stuck.TEST_PUBLIC)
    ev = stuck.read_rows(os.path.join(export, 'eval.jsonl'))
    tr = stuck.read_rows(os.path.join(export, 'train.jsonl'))
    ungrouped = sorted({r['session'] for r in ev if r['session'] not in groups})
    if ungrouped:
        sys.exit(f'{len(ungrouped)} settled-stretch sessions are not in {groups_path}')
    leaks = 0
    for g in ['0', '1', '2', '3', '4', 'final']:
        name = 'final' if g == 'final' else f'fold-{g}'
        # a test-public session never trains, as stuck.group_of; an ungrouped one trains every fold, as before
        rows = downsample([r for r in tr if r['session'] not in final and groups.get(r['session']) not in (g, 'final')])
        stuck.write_private(os.path.join(out, name), 'train.jsonl',
                            [{'prompt': r['prompt'], 'completion': CODES[r['label']]} for r in rows], lines=True)
        counts = {(r['label'], r['kind']): 0 for r in rows}
        for r in rows:
            counts[(r['label'], r['kind'])] += 1
        line = f'{name}: train {dict(sorted(counts.items()))}'
        held = [r for r in ev if groups[r['session']] == g]
        stuck.write_private(os.path.join(out, name), 'eval.jsonl', [{**r, 'group': g} for r in held], lines=True)
        # a held-out window must not also be a training window, whatever the session
        overlap = len({_window(r['prompt']) for r in held} & {_window(r['prompt']) for r in rows})
        leaks += overlap > 0
        print(f'{line} eval {len(held)} window overlap {overlap}')
    print('gate:', {k: v.get('passes') for k, v in meta.get('gate', {}).items()})
    if leaks:
        sys.exit(f'{leaks} folds have a training window equal to a held-out window')


def _join_key(r):
    return r['session'], round(r['at'], 6)  # `at` is a float: both sides round to 6 places so equal times match


def compare(scores_path, oof_path):
    """Reader against the 5a v2 baseline per kind, paired by stretch. Returns (lines, unmatched): unmatched counts the
    baseline rows of groups 0..4 with no successful reader score. Prints counts, rates and intervals only."""
    import numpy as np
    oof = stuck.read_rows(oof_path)
    group_of = {_join_key(r): r['group'] for r in oof}
    got, seen = {}, set()
    for r in stuck.read_rows(scores_path):
        k = _join_key(r)
        if k in seen:
            sys.exit('a (session, at) appears twice in the scores')
        seen.add(k)
        if k in group_of and r.get('group') != group_of[k]:
            sys.exit('a score row has no group or a group other than the baseline\'s: not out-of-fold')
        if r.get('p') is not None:
            got[k] = r['p']
    fmt = lambda v: 'null' if v is None else f'{v:+.3f}'
    lines, unmatched = [], 0
    for report_only in (False, True):
        part = [r for r in oof if (r['group'] == 'final') == report_only]
        for kind in sorted({r['kind'] for r in part}):
            mine = [r for r in part if r['kind'] == kind]
            hit = [r for r in mine if _join_key(r) in got]
            if not report_only:
                unmatched += len(mine) - len(hit)
            y = np.array([r['label'] == 'stuck' for r in hit], dtype=int)
            s = np.array([got[_join_key(r)] for r in hit], dtype=float)
            b = np.array([r['p'] for r in hit], dtype=float)
            by = {}
            for i, r in enumerate(hit):
                by.setdefault(r['session'], []).append(i)
            by = {k: (y[v], s[v], b[v]) for k, v in by.items()}
            dropped = [0]

            def diff(y, s, b):
                d = None if None in (stuck._auroc(y, s), stuck._auroc(y, b)) else stuck._auroc(y, s) - stuck._auroc(y, b)
                dropped[0] += d is None
                return d
            point = diff(y, s, b) if len(y) else None
            dropped[0] = 0  # the point estimate is not a bootstrap draw
            ci = stuck._interval(by, diff, level=0.90) if by else None
            n_dropped = dropped[0]
            ci = 'null' if ci is None else f'[{ci[0]:+.3f}, {ci[1]:+.3f}]'
            a, c = (stuck._auroc(y, s), stuck._auroc(y, b)) if len(y) else (None, None)
            f3 = lambda v: 'null' if v is None else f'{v:.3f}'
            lines.append(f"{'final (report only)' if report_only else 'groups 0-4'} {kind}: n {len(hit)} of {len(mine)}, "
                         f"{len(by)} sessions, AUROC reader {f3(a)}, baseline {f3(c)}, "
                         f"difference {fmt(point)} 90% {ci}, {n_dropped} of 1000 draws dropped (one class)")
    return lines, unmatched


def main(argv):
    p = argparse.ArgumentParser()
    p.add_argument('cmd', choices=['folds', 'compare'])
    p.add_argument('export', help='folds: the export folder; compare: the reader scores file')
    p.add_argument('oof', nargs='?', help='compare: the baseline oof.jsonl')
    p.add_argument('--groups')
    p.add_argument('--out')
    p.add_argument('--test-public', help='default: the testset file; none if it does not exist')
    a = p.parse_args(argv)
    if a.cmd == 'folds':
        if not (a.groups and a.out):
            p.error('folds needs --groups and --out')
        return folds(a.export, a.groups, a.out, a.test_public)
    if not a.oof:
        p.error('compare needs <scores> <oof.jsonl>')
    lines, unmatched = compare(a.export, a.oof)
    print('\n'.join(lines))
    if unmatched:
        sys.exit(f'{unmatched} baseline rows of groups 0-4 have no reader score')


if __name__ == '__main__':
    main(sys.argv[1:])
