import json
import math
import os
import stat

import numpy as np

import stuck


def row(session, label='stuck', kind='claude', staged=False):
    return {'session': session, 'kind': kind, 'public': False, 'staged': staged, 'at': 0.0,
            'detector': 'repeat_error', 'hours': 1.0, 'label': label, 'features': {}}


def test_a_frozen_public_test_session_is_final_and_in_no_group():
    g = stuck.groups([row('a'), row('b')], {'a'})
    assert g['a'] == 'final' and g['b'] in '01234'


def test_no_session_is_in_two_groups():
    rows = [row(f's{i}', 'stuck' if i % 3 == 0 else 'false alarm') for i in range(50)] * 2
    g = stuck.groups(rows, set())
    assert len(g) == 50


def test_stuck_sessions_spread_evenly():
    g = stuck.groups([row(f's{i}') for i in range(33)], set())
    counts = [list(g.values()).count(str(k)) for k in range(5)]
    assert sorted(counts) == [6, 6, 7, 7, 7]


def test_the_grouping_is_deterministic_and_skips_staged_rows():
    rows = [row(f's{i}') for i in range(10)] + [row('x', staged=True)]
    assert stuck.groups(rows, set()) == stuck.groups(list(reversed(rows)), set())
    assert 'x' not in stuck.groups(rows, set())


def test_the_gate_counts_sessions_not_rows():
    rows = [row(f's{i % 2}') for i in range(40)] + [row(f'f{i}', 'false alarm') for i in range(40)]
    g = stuck.groups(rows, set())
    out = stuck.gate(rows, g)['claude']
    assert out['stuck_sessions'] == 2 and out['stretches'] == 80 and not out['passes']


def test_the_gate_needs_both_outcomes_per_kind_and_ignores_final():
    rows = [row(f's{i}') for i in range(40)]
    assert stuck.gate(rows, stuck.groups(rows, set()))['claude']['passes'] is False
    rows += [row(f'f{i}', 'false alarm') for i in range(40)]
    assert stuck.gate(rows, stuck.groups(rows, set()))['claude']['passes'] is True
    final = {r['session'] for r in rows[:20]}  # 20 stuck sessions become final
    out = stuck.gate(rows, stuck.groups(rows, final))['claude']
    assert out['stuck_sessions'] == 20 and out['passes'] is False


def test_one_kind_failing_does_not_stop_the_other():
    rows = [row(f's{i}') for i in range(30)] + [row(f'f{i}', 'false alarm') for i in range(30)]
    rows += [row('c1', kind='codex'), row('c2', 'false alarm', kind='codex'), row('c3', None, kind='codex')]
    out = stuck.gate(rows, stuck.groups(rows, set()))
    assert out['claude']['passes'] and not out['codex']['passes']
    assert out['codex']['unscored'] == 1


def test_the_cli_writes_private_groups_and_exits_3_when_nothing_passes(tmp_path, capsys):
    src = tmp_path / 'stretches.jsonl'
    src.write_text(json.dumps(row('a')) + '\n')
    tp = tmp_path / 'tp.jsonl'
    tp.write_text(json.dumps({'session': 'b', 'text': 'x'}) + '\n')
    state = tmp_path / 'state'
    assert stuck.main(['groups', str(src), '--test-public', str(tp), '--state', str(state)]) == 3
    assert stat.S_IMODE(os.stat(state / 'groups.json').st_mode) == 0o600
    assert stat.S_IMODE(os.stat(state).st_mode) == 0o700
    assert json.loads((state / 'groups.json').read_text())['gate']['claude']['stuck_sessions'] == 1
    assert 'claude' in capsys.readouterr().out


def frow(session, label, x, kind='claude', at=0.0):
    f = {n: 0.0 for n in stuck.NAMES}
    f['alarm_ratio'] = x
    f['repeat_same'] = x * 0.5 + (at % 3)
    f['codex'] = float(kind == 'codex')
    return {**row(session, label, kind), 'at': at, 'features': f}


def fitted_rows(n=60):
    rng = np.random.default_rng(1)
    rows = []
    for i in range(n):
        lab = 'stuck' if i % 2 == 0 else 'false alarm'
        rows.append(frow(f's{i // 2}', lab, rng.normal(1.0 if lab == 'stuck' else -1.0), at=float(i)))
    return rows


def test_weights_round_trip_to_the_same_probabilities():
    rows = fitted_rows()
    pipe = stuck.fit(rows)
    scaler, lr = pipe.named_steps['standardscaler'], pipe.named_steps['logisticregression']
    x = stuck.log1p_clipped(stuck.matrix(rows[:20]))
    z = ((x - scaler.mean_) / scaler.scale_) @ lr.coef_[0] + lr.intercept_[0]
    assert np.allclose(1 / (1 + np.exp(-z)), pipe.predict_proba(stuck.matrix(rows[:20]))[:, 1], atol=1e-9)


def test_log_transform_matches_rust_formula():
    first = stuck.pipeline().steps[0][1]
    got = first.transform(np.array([[-5, 0, 1, 1e6, np.nan]]))
    assert np.allclose(got, [[0, 0, math.log(2), math.log(1e6 + 1), 0]], atol=1e-12)


def test_c_is_fixed_at_one():
    assert stuck.fit(fitted_rows()).named_steps['logisticregression'].C == 1
    assert not hasattr(stuck, 'CS') and not hasattr(stuck, 'choose_c')


def test_export_names_the_transform(tmp_path):
    rows = fitted_rows()
    stuck.export(stuck.fit(rows), str(tmp_path), rows, stuck.parity_sample(rows))
    w = json.loads((tmp_path / 'weights.json').read_text())
    assert w['transform'] == 'log1p' and w['C'] == 1


def test_unlabelled_rows_are_never_trained_on():
    rows = fitted_rows()
    extra = [frow(f'u{i}', None, 50.0, at=float(i)) for i in range(10)]
    a, b = stuck.fit(rows), stuck.fit(rows + extra)
    assert np.allclose(a.predict_proba(stuck.matrix(rows)), b.predict_proba(stuck.matrix(rows)))


def test_an_out_of_fold_score_never_comes_from_a_model_that_saw_its_session():
    rows = fitted_rows(80)
    rows += [frow('odd', 'false alarm', 9.0, at=100.0), frow('odd', 'false alarm', 9.0, at=101.0)]
    grp = stuck.groups(rows, set())
    p = lambda rs: next(r['p'] for r in stuck.crossfit(rs, grp) if r['session'] == 'odd' and r['at'] == 100.0)
    before = p(rows)
    changed = [r for r in rows if r['at'] != 101.0] + [frow('odd', 'stuck', -9.0, at=101.0)]
    assert p(changed) == before


def test_final_sessions_are_never_trained_on_and_get_the_shipped_model():
    rows = fitted_rows()
    fin = [frow('fin', 'false alarm', 40.0, at=1.0), frow('fin', 'stuck', -40.0, at=2.0)]
    grp = stuck.groups(rows + fin, {'fin'})
    oof = stuck.crossfit(rows + fin, grp)
    assert {r['group'] for r in oof if r['session'] == 'fin'} == {'final'}
    shipped = stuck.fit([r for r in rows if grp[r['session']] != 'final'])
    got = [r['p'] for r in oof if r['session'] == 'fin']
    assert np.allclose(got, shipped.predict_proba(stuck.matrix(fin))[:, 1])
    assert all(set(r) == {'session', 'kind', 'at', 'hours', 'label', 'group', 'p'} for r in oof)


def test_the_cli_writes_private_oof_weights_and_parity_and_prints_no_text(tmp_path, capsys):
    rows = fitted_rows(120) + [frow('fin', 'stuck', 1.0, at=1.0), frow('fin', 'false alarm', -1.0, at=2.0),
                                frow('stage', 'stuck', 1.0, at=3.0), frow('nolabel', None, 1.0, at=4.0)]
    rows[-2]['staged'] = True
    src = tmp_path / 's.jsonl'
    src.write_text(''.join(json.dumps(r) + '\n' for r in rows))
    tp = tmp_path / 'tp.jsonl'
    tp.write_text(json.dumps({'session': 'fin'}) + '\n')
    state = tmp_path / 'state'
    gate_rows = [frow(f'g{i}', 'stuck' if i % 2 else 'false alarm', 1.0) for i in range(80)]
    (tmp_path / 'g.jsonl').write_text(''.join(json.dumps(r) + '\n' for r in rows + gate_rows))
    assert stuck.main(['groups', str(tmp_path / 'g.jsonl'), '--test-public', str(tp), '--state', str(state)]) == 0
    assert stuck.main(['train', str(tmp_path / 'g.jsonl'), '--state', str(state)]) == 0
    for name in ['oof.jsonl', 'weights.json', 'parity.json']:
        assert stat.S_IMODE(os.stat(state / name).st_mode) == 0o600
    w = json.loads((state / 'weights.json').read_text())
    assert w['names'] == stuck.NAMES and len(w['coef']) == 18 and w['C'] == 1
    par = json.loads((state / 'parity.json').read_text())
    assert len(par['p']) == 50 and len(par['features'][0]) == 18
    oof = [json.loads(l) for l in (state / 'oof.jsonl').read_text().splitlines()]
    assert {'stage', 'nolabel'}.isdisjoint(r['session'] for r in oof)
    assert 'AUROC' in capsys.readouterr().out


def test_recall_at_the_alarm_share_ignores_row_order_among_ties():
    y = np.array([1, 0, 0, 1, 0, 0, 0, 0])
    s = np.ones(8)
    assert stuck._recall(y, s) == y.mean()
    assert stuck._recall(y[::-1], s) == y.mean()
    assert stuck._recall(y, np.array([2.0, 1, 1, 1, 0, 0, 0, 0])) == (1 + 1 / 3) / 2  # one above the cut, one slot among 3 tied rows holding 1 stuck


def test_the_exported_files_replay_to_the_same_probabilities(tmp_path):
    rows = fitted_rows()
    stuck.export(stuck.fit(rows), str(tmp_path), rows, stuck.parity_sample(rows))
    w = json.loads((tmp_path / 'weights.json').read_text())
    par = json.loads((tmp_path / 'parity.json').read_text())
    z = ((stuck.log1p_clipped(np.array(par['features'])) - w['mean']) / w['scale']) @ w['coef'] + w['intercept']
    assert np.allclose(1 / (1 + np.exp(-z)), par['p'], atol=1e-9)


def test_one_class_training_fails_with_a_clear_message():
    import pytest
    with pytest.raises(ValueError, match='only one class'):
        stuck.fit([frow(f's{i}', 'stuck', 1.0) for i in range(5)])


def test_interval_level():
    by = {f's{i}': (np.array([i % 2, 1 - i % 2]), np.array([i / 10, 1 - i / 10]), np.array([0.0, 0.0])) for i in range(8)}
    f = lambda y, s, a: float((s * np.arange(len(s))).sum())
    lo90, hi90 = stuck._interval(by, f, level=0.90)
    lo95, hi95 = stuck._interval(by, f)
    assert lo95 <= lo90 <= hi90 <= hi95 and (lo90, hi90) != (lo95, hi95)


def test_compare_reports_a_paired_difference(tmp_path, capsys):
    rng = np.random.default_rng(3)
    stretches, old, new = [], [], []
    for i in range(40):
        for j in range(3):
            lab = 'stuck' if (i + j) % 2 else 'false alarm'
            at = i * 10 + j + 0.1234567
            r = frow(f's{i}', lab, 0.0, at=at)
            r['features']['unproductive_tail'] = float(lab == 'stuck')
            o = {'session': f's{i}', 'kind': 'claude', 'at': at, 'hours': 1.0, 'label': lab, 'group': str(i % 5)}
            stretches.append(r)
            old.append({**o, 'p': float(rng.random())})
            new.append({**o, 'p': 0.9 if lab == 'stuck' else 0.1})
    new.append({**new[0], 'group': 'final'})  # a final row with a matching session and time is excluded
    old.append({**old[0], 'group': 'final'})
    paths = {}
    for name, rows in [('s', stretches), ('old', old), ('new', new), ('same', old)]:
        paths[name] = tmp_path / f'{name}.jsonl'
        paths[name].write_text(''.join(json.dumps(r) + '\n' for r in rows))

    def run(a, b):
        assert stuck.main(['compare', str(paths[a]), str(paths[b]), '--stretches', str(paths['s'])]) == 0
        return json.loads(capsys.readouterr().out)

    better = run('old', 'new')
    assert better['rows'] == 120 and better['old_rows'] == better['new_rows'] == 120
    assert better['dropped_no_old'] == better['dropped_no_stretch'] == better['label_disagreements'] == 0
    assert better['draws_used'] == 2000
    assert better['new_auroc'] == 1.0 and better['tail_auroc'] == 1.0
    assert better['difference'] > 0 and better['lower_90'] > 0 and better['lower_90'] <= better['upper_90']
    assert list(better)[:7] == ['rows', 'old_auroc', 'new_auroc', 'difference', 'lower_90', 'upper_90', 'tail_auroc']
    same = run('old', 'same')
    assert same['difference'] == 0 and same['lower_90'] == 0 and same['upper_90'] == 0


def test_compare_refuses_inputs_that_cannot_be_paired(tmp_path, capsys):
    def write(name, rows):
        p = tmp_path / name
        p.write_text(''.join(json.dumps(r) + '\n' for r in rows))
        return str(p)

    st = [frow(f's{i}', 'stuck' if i % 2 else 'false alarm', 0.0, at=float(i)) for i in range(6)]
    oof = [{'session': r['session'], 'kind': 'claude', 'at': r['at'], 'hours': 1.0, 'label': r['label'],
            'group': '0', 'p': 0.5 + i / 20} for i, r in enumerate(st)]
    s = write('s', st)

    def run(a, b, stretches=s):
        code = stuck.main(['compare', write('a', a), write('b', b), '--stretches', stretches])
        return code, capsys.readouterr()

    assert run(oof, oof)[0] == 0
    code, out = run(oof, [{**r, 'label': 'stuck'} for r in oof])
    assert code == 1 and 'label the same row differently' in out.err and out.out == ''
    assert run(oof, [{**r, 'at': r['at'] + 100} for r in oof])[1].err.startswith('no rows joined')
    assert 'duplicate rows' in run(oof + oof[:1], oof)[1].err
    assert 'duplicate rows' in run(oof, oof, write('d', st + st[:1]))[1].err
    assert 'one class' in run([{**r, 'label': 'stuck'} for r in oof], [{**r, 'label': 'stuck'} for r in oof])[1].err
