"""Cross-fitted training files for the state reader (ladder part 8).

folds <export dir> --groups <groups.json> --out <dir>: fold-<g>/train.jsonl and eval.jsonl for g in 0..4, and
final/train.jsonl. Every training file leaves out the sessions of its held-out group. Prints counts only."""
import argparse
import hashlib
import json
import os
import sys

import stuck

CODES = {'stuck': ' A', 'progress': ' B'}  # as LABELS in src/ladder/reader.rs
PER_STUCK = 4


def _key(r):
    return hashlib.sha256((r['session'] + '\0' + r['prompt']).encode()).hexdigest()


def downsample(rows):
    """All stuck rows, and at most PER_STUCK progress rows per stuck row, picked by hash of (session, prompt)."""
    stuck_rows = [r for r in rows if r['label'] == 'stuck']
    progress = sorted((r for r in rows if r['label'] != 'stuck'), key=_key)
    return stuck_rows + progress[:PER_STUCK * len(stuck_rows)]


def folds(export, groups_path, out):
    with open(groups_path) as f:
        meta = json.load(f)
    groups = meta['groups']
    ev = stuck.read_rows(os.path.join(export, 'eval.jsonl'))
    tr = stuck.read_rows(os.path.join(export, 'train.jsonl'))
    ungrouped = sorted({r['session'] for r in ev if r['session'] not in groups})
    if ungrouped:
        sys.exit(f'{len(ungrouped)} settled-stretch sessions are not in {groups_path}')
    for g in ['0', '1', '2', '3', '4', 'final']:
        name = 'final' if g == 'final' else f'fold-{g}'
        rows = downsample([r for r in tr if groups.get(r['session']) not in (g, 'final')])
        stuck.write_private(os.path.join(out, name), 'train.jsonl',
                            [{'prompt': r['prompt'], 'completion': CODES[r['label']]} for r in rows], lines=True)
        counts = {(r['label'], r['kind']): 0 for r in rows}
        for r in rows:
            counts[(r['label'], r['kind'])] += 1
        line = f'{name}: train {dict(sorted(counts.items()))}'
        if g != 'final':
            held = [r for r in ev if groups[r['session']] == g]
            stuck.write_private(os.path.join(out, name), 'eval.jsonl', held, lines=True)
            line += f' eval {len(held)}'
        print(line)
    print('gate:', {k: v.get('passes') for k, v in meta.get('gate', {}).items()})


def main(argv):
    p = argparse.ArgumentParser()
    p.add_argument('cmd', choices=['folds'])
    p.add_argument('export')
    p.add_argument('--groups', required=True)
    p.add_argument('--out', required=True)
    a = p.parse_args(argv)
    folds(a.export, a.groups, a.out)


if __name__ == '__main__':
    main(sys.argv[1:])
