import json
import os
import subprocess
import sys

import pytest

import reader

HERE = os.path.dirname(os.path.abspath(__file__))
GROUPS = {'a0': '0', 'a1': '1', 'a2': '2', 'a3': '3', 'a4': '4', 'f': 'final'}


def jl(path, rows):
    with open(path, 'w') as f:
        f.writelines(json.dumps(r) + '\n' for r in rows)


def setup(tmp_path, groups=GROUPS, extra_eval=()):
    exp = tmp_path / 'exp'
    exp.mkdir()
    train = [{'session': s, 'kind': 'claude', 'staged': False, 'label': 'stuck', 'prompt': 'p-' + s} for s in groups]
    train += [{'session': s, 'kind': 'claude', 'staged': False, 'label': 'progress', 'prompt': f'q{i}-{s}'}
              for s in groups for i in range(2)]
    train += [{'session': 'staged1', 'kind': 'claude', 'staged': True, 'label': 'stuck', 'prompt': 'st'}]
    jl(exp / 'train.jsonl', train)
    ev = [{'session': s, 'kind': 'claude', 'at': 1.0, 'label': 'stuck', 'prompt': 'e-' + s} for s in groups]
    jl(exp / 'eval.jsonl', ev + list(extra_eval))
    gp = tmp_path / 'groups.json'
    gp.write_text(json.dumps({'groups': groups, 'gate': {'claude': {'passes': True}}}))
    return exp, gp


def run(exp, gp, out):
    tp = os.path.join(os.path.dirname(str(gp)), 'test-public.jsonl')  # a fixture, never the real default
    jl(tp, [])
    return subprocess.run([sys.executable, os.path.join(HERE, 'reader.py'), 'folds', str(exp), '--groups', str(gp),
                           '--out', str(out), '--test-public', tp], capture_output=True, text=True)


def sessions(path):
    return {json.loads(l)['prompt'] for l in open(path)}


def test_fold_excludes_held_out(tmp_path):
    exp, gp = setup(tmp_path)
    assert run(exp, gp, tmp_path / 'o').returncode == 0
    for g in '01234':
        p = sessions(tmp_path / 'o' / f'fold-{g}' / 'train.jsonl')
        assert f'p-a{g}' not in p and 'p-f' not in p
        assert {json.loads(l)['prompt'] for l in open(tmp_path / 'o' / f'fold-{g}' / 'eval.jsonl')} == {f'e-a{g}'}


def test_final_excludes_final(tmp_path):
    exp, gp = setup(tmp_path)
    run(exp, gp, tmp_path / 'o')
    p = sessions(tmp_path / 'o' / 'final' / 'train.jsonl')
    assert 'p-f' not in p and 'p-a0' in p


def test_unknown_sessions_train_only(tmp_path):
    exp, gp = setup(tmp_path)
    run(exp, gp, tmp_path / 'o')
    for d in ['fold-0', 'fold-3', 'final']:
        assert 'st' in sessions(tmp_path / 'o' / d / 'train.jsonl')
    assert all('st' not in sessions(tmp_path / 'o' / f'fold-{g}' / 'eval.jsonl') for g in '01234')


def test_rows_are_prompt_and_code(tmp_path):
    exp, gp = setup(tmp_path)
    run(exp, gp, tmp_path / 'o')
    rows = [json.loads(l) for l in open(tmp_path / 'o' / 'final' / 'train.jsonl')]
    assert all(set(r) == {'prompt', 'completion'} and r['completion'] in (' stuck', ' progress') for r in rows)
    assert oct(os.stat(tmp_path / 'o' / 'final' / 'train.jsonl').st_mode & 0o777) == '0o600'


def test_progress_downsampled_to_four_per_stuck():
    rows = [{'session': 's', 'label': 'stuck', 'prompt': 'x'}] + [
        {'session': 's', 'label': 'progress', 'prompt': str(i)} for i in range(20)]
    out = reader.downsample(rows)
    assert [r['label'] for r in out].count('progress') == 4 and [r['label'] for r in out].count('stuck') == 1


def test_every_eval_session_grouped(tmp_path):
    exp, gp = setup(tmp_path, extra_eval=[{'session': 'zz', 'kind': 'claude', 'at': 1.0, 'label': 'stuck',
                                           'prompt': 'e'}])
    assert run(exp, gp, tmp_path / 'o').returncode != 0


def test_never_writes_groups(tmp_path):
    exp, gp = setup(tmp_path)
    before = gp.read_bytes()
    run(exp, gp, tmp_path / 'o')
    assert gp.read_bytes() == before


def test_manifest_fields(tmp_path):
    secret = 'SECRET-EXAMPLE-TEXT'
    jl(tmp_path / 'train.jsonl', [{'prompt': secret + str(i), 'completion': ' stuck' if i % 2 else ' progress'} for i in range(3)])
    out = tmp_path / 'adapter'
    r = subprocess.run([sys.executable, os.path.join(HERE, 'reader_train.py'), str(tmp_path / 'train.jsonl'),
                        '--base', 'unsloth/Qwen3.5-0.8B', '--out', str(out), '--dry-run'], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    text = (out / 'manifest.json').read_text()
    m = json.loads(text)
    for k in ('base', 'base_revision', 'rows', 'rows_dropped', 'dropped_share', 'steps', 'seed', 'final_loss',
              'unsloth_version', 'transformers_version'):
        assert k in m
    assert m['rows'] == 3 and m['seed'] == 3407 and m['final_loss'] is None
    assert secret not in text and secret not in r.stdout + r.stderr


def _oof(rows):
    return [{'session': s, 'kind': 'claude', 'at': at, 'hours': 1.0, 'label': lab, 'group': g, 'p': p}
            for s, at, lab, g, p in rows]


def _pair(tmp_path, reader_p, extra=()):
    base = [(f's{i}', 1.5, 'stuck' if i % 2 else 'false alarm', str(i % 5), p) for i, p in enumerate(
        [.9, .1, .8, .7, .2, .6, .3, .95, .05, .85, .15, .75])] + list(extra)
    oof = _oof(base)
    scores = [{'session': r['session'], 'kind': 'claude', 'at': r['at'], 'group': r['group'],
               'label': 'stuck' if r['label'] == 'stuck' else 'progress', 'p': q}
              for r, q in zip(oof, reader_p or [r['p'] for r in oof])]
    jl(tmp_path / 'scores.jsonl', scores)
    jl(tmp_path / 'oof.jsonl', oof)
    return subprocess.run([sys.executable, os.path.join(HERE, 'reader.py'), 'compare', str(tmp_path / 'scores.jsonl'),
                           str(tmp_path / 'oof.jsonl')], capture_output=True, text=True)


def test_compare_paired(tmp_path):
    r = _pair(tmp_path, None)
    assert r.returncode == 0, r.stderr
    assert 'difference +0.000 90% [+0.000, +0.000]' in r.stdout


def test_compare_refuses_partial_join(tmp_path):
    r = _pair(tmp_path, None)
    rows = [json.loads(l) for l in open(tmp_path / 'scores.jsonl')][:-1]
    jl(tmp_path / 'scores.jsonl', rows)
    r = subprocess.run([sys.executable, os.path.join(HERE, 'reader.py'), 'compare', str(tmp_path / 'scores.jsonl'),
                        str(tmp_path / 'oof.jsonl')], capture_output=True, text=True)
    assert r.returncode != 0 and '1 baseline rows' in r.stderr


def test_compare_refuses_in_sample_scores_and_duplicates(tmp_path):
    _pair(tmp_path, None)
    rows = [json.loads(l) for l in open(tmp_path / 'scores.jsonl')]
    args = [sys.executable, os.path.join(HERE, 'reader.py'), 'compare', str(tmp_path / 'scores.jsonl'),
            str(tmp_path / 'oof.jsonl')]
    jl(tmp_path / 'scores.jsonl', [dict(rows[0], group='final')] + rows[1:])
    r = subprocess.run(args, capture_output=True, text=True)
    assert r.returncode != 0 and 'not out-of-fold' in r.stderr
    jl(tmp_path / 'scores.jsonl', [{k: v for k, v in rows[0].items() if k != 'group'}] + rows[1:])
    assert subprocess.run(args, capture_output=True, text=True).returncode != 0
    jl(tmp_path / 'scores.jsonl', rows + rows[:1])
    assert 'twice' in subprocess.run(args, capture_output=True, text=True).stderr


def test_folds_write_group_into_eval(tmp_path):
    exp, gp = setup(tmp_path)
    out = tmp_path / 'out'
    assert run(exp, gp, out).returncode == 0
    g = json.loads(open(out / 'fold-0' / 'eval.jsonl').readline())['group']
    assert g == '0'


def test_folds_write_final_eval_and_compare_keeps_it_report_only(tmp_path):
    exp, gp = setup(tmp_path)
    out = tmp_path / 'out'
    assert run(exp, gp, out).returncode == 0
    rows = [json.loads(l) for l in open(out / 'final' / 'eval.jsonl')]
    assert [r['group'] for r in rows] == ['final'] and rows[0]['session'] == 'f'
    r = _pair(tmp_path, None, extra=[('sf', 1.5, 'stuck', 'final', .5), ('sg', 1.5, 'false alarm', 'final', .4)])
    assert r.returncode == 0 and 'final (report only) claude: n 2 of 2' in r.stdout
    assert 'groups 0-4 claude: n 12 of 12' in r.stdout


def test_folds_refuse_a_window_shared_with_another_session(tmp_path):
    exp, gp = setup(tmp_path)
    rows = [json.loads(l) for l in open(exp / 'train.jsonl')]
    win = lambda t: f'head\n<<<WINDOW\n{t}\nWINDOW>>>\ntail'
    rows += [{'session': 'a1', 'kind': 'claude', 'staged': False, 'label': 'stuck', 'prompt': win('same')}]
    jl(exp / 'train.jsonl', rows)
    ev = [json.loads(l) for l in open(exp / 'eval.jsonl')]
    ev[0]['prompt'] = 'other head\n<<<WINDOW\nsame\nWINDOW>>>\nother tail'
    jl(exp / 'eval.jsonl', ev)
    r = run(exp, gp, tmp_path / 'o')
    assert r.returncode != 0 and 'window overlap 1' in r.stdout and 'same' not in r.stdout + r.stderr


def test_folds_leave_out_test_public_sessions(tmp_path):
    exp, gp = setup(tmp_path, groups={**GROUPS, 'pub': '2'})
    tp = tmp_path / 'tp.jsonl'
    jl(tp, [{'session': 'pub'}])
    r = subprocess.run([sys.executable, os.path.join(HERE, 'reader.py'), 'folds', str(exp), '--groups', str(gp),
                        '--out', str(tmp_path / 'o'), '--test-public', str(tp)], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    for d in ['fold-0', 'fold-1', 'fold-3', 'fold-4', 'final']:
        p = sessions(tmp_path / 'o' / d / 'train.jsonl')
        assert 'p-pub' not in p



def test_folds_take_a_missing_default_test_public_as_none(tmp_path):
    exp, gp = setup(tmp_path)
    # the default file lives under XDG_STATE_HOME: an empty fixture folder here, never the real state
    env = {**os.environ, 'XDG_STATE_HOME': str(tmp_path / 'state')}
    folds = lambda out, *more: subprocess.run([sys.executable, os.path.join(HERE, 'reader.py'), 'folds', str(exp),
                                               '--groups', str(gp), '--out', str(tmp_path / out), *more],
                                              capture_output=True, text=True, env=env)
    r = folds('o')
    assert r.returncode == 0, r.stderr
    assert 'p-a1' in sessions(tmp_path / 'o' / 'fold-0' / 'train.jsonl')
    # a file named on purpose must exist
    r = folds('o2', '--test-public', str(tmp_path / 'missing.jsonl'))
    assert r.returncode != 0 and 'FileNotFoundError' in r.stderr
