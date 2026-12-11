import json
import math
import re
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
    assert better['dropped_no_old'] == better['dropped_no_stretch'] == 0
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


# --- broad: train on turn points, score the alarm stretches out of fold ---

def point(session, label, x, how=None, staged=False, at=0.0):
    f = {n: 0.0 for n in stuck.NAMES}
    f['unproductive_tail'] = max(x, 0.0)
    f['fails_last10'] = max(x + 1.0, 0.0)
    how = how or ('censored' if label is None else 'timeout' if label == 'stuck' else 'progress')
    return {'session': session, 'kind': 'claude', 'public': False, 'staged': staged, 'at': at, 'call': 5,
            'label': label, 'how': how, 'end': 'stop', 'observed': 1.0, 'gap_after': 1.0, 'polling': False,
            'features': f}


def broad_world(n=30):
    """n sessions, each with stuck/progress points and stuck/false-alarm stretches; groups from stuck.groups."""
    rng = np.random.default_rng(5)
    points, stretches = [], []
    for i in range(n):
        s = f'sess{i}'
        for j in range(6):
            lab = 'stuck' if j % 2 else 'progress'
            how = 'interrupted' if lab == 'stuck' and j == 5 else None
            points.append(point(s, lab, rng.normal(2.0 if lab == 'stuck' else 0.0), how=how, at=float(j)))
        for j in range(2):
            lab = 'stuck' if (i + j) % 2 else 'false alarm'
            r = frow(s, lab, rng.normal(), at=100.0 + j)
            r['features']['unproductive_tail'] = max(rng.normal(2.0 if lab == 'stuck' else 0.0), 0.0)
            r['features']['fails_last10'] = r['features']['unproductive_tail'] + 1.0
            stretches.append(r)
    return points, stretches


def record_fit(monkeypatch):
    calls = []
    real = stuck.fit

    def spy(rows, *a, **k):
        calls.append((list(rows), k.get('weights')))
        return real(rows, *a, **k)
    monkeypatch.setattr(stuck, 'fit', spy)
    return calls


def test_no_held_out_session_trains_its_scorer(monkeypatch):
    points, stretches = broad_world()
    grp = stuck.groups(stretches, set())
    calls = record_fit(monkeypatch)
    for recipe in ('broad', 'pooled', 'broad-gbm'):
        calls.clear()
        out = stuck.broad_crossfit(points, stretches, grp, set(), recipe)
        held = sorted({r['group'] for r in out})
        assert len(calls) == len(held) and len(held) >= 2
        for g, (rows, _) in zip(held, calls):
            assert all(stuck.group_of(r['session'], grp, set()) not in (g, 'final') for r in rows)


def test_a_test_public_session_never_trains(monkeypatch):
    points, stretches = broad_world()
    grp = stuck.groups(stretches, set())
    points += [point('pub', 'stuck', 5.0, at=1.0), point('pub', 'progress', 0.0, at=2.0)]
    stretches += [frow('pub', 'stuck', 1.0, at=1.0)]
    assert 'pub' not in grp and stuck.group_of('pub', grp, {'pub'}) == 'final'
    calls = record_fit(monkeypatch)
    for recipe in ('broad', 'pooled'):
        out = stuck.broad_crossfit(points, stretches, grp, {'pub'}, recipe)
        assert 'pub' not in {r['session'] for r in out}
    stuck.repeated(points, stretches, {'pub'}, splits=2)
    stuck.validity(points, grp, {'pub'})
    assert calls and all('pub' not in {r['session'] for r in rows} for rows, _ in calls)


def test_unknown_sessions_get_the_hash_group():
    assert stuck.group_of('zz', {}, set()) == str(stuck._h('zz') % 5)
    assert stuck.group_of('zz', {'zz': '3'}, set()) == '3'
    assert stuck.group_of('zz', {'zz': '3'}, {'zz'}) == 'final'


def test_broad_rows_join_every_baseline_row(tmp_path, capsys):
    points, stretches = broad_world()
    stretches += [frow('nolab', None, 1.0, at=1.0), {**frow('stg', 'stuck', 1.0, at=1.0), 'staged': True}]
    grp = stuck.groups(stretches, set())
    oof = [r for r in stuck.crossfit(stretches, grp) if r['group'] != 'final']
    want = [r for r in stuck.usable(stretches) if grp.get(r['session']) in list('01234')]
    paths = {}
    for name, rows in [('s', stretches), ('old', oof)]:
        paths[name] = tmp_path / f'{name}.jsonl'
        paths[name].write_text(''.join(json.dumps(r) + '\n' for r in rows))
    for recipe in ('broad', 'pooled', 'broad-gbm'):
        out = stuck.broad_crossfit(points, stretches, grp, set(), recipe)
        assert len(out) == len(want)
        assert all(set(r) == {'session', 'kind', 'at', 'hours', 'label', 'group', 'p'} for r in out)
        paths['new'] = tmp_path / 'new.jsonl'
        paths['new'].write_text(''.join(json.dumps(r) + '\n' for r in out))
        assert stuck.main(['compare', str(paths['old']), str(paths['new']), '--stretches', str(paths['s'])]) == 0
        got = json.loads(capsys.readouterr().out)
        assert got['dropped_no_old'] == 0 and got['rows'] == len(want)


def test_staged_and_censored_points_never_train(monkeypatch):
    points, stretches = broad_world()
    points += [point('sess1', 'stuck', 9.0, staged=True, at=50.0), point('sess2', None, 9.0, at=51.0)]
    assert len(stuck.broad_usable(points)) == len(points) - 2
    grp = stuck.groups(stretches, set())
    calls = record_fit(monkeypatch)
    stuck.broad_crossfit(points, stretches, grp, set(), 'broad')
    stuck.validity(points, grp, set())
    stuck.repeated(points, stretches, set(), splits=2)
    trained = [r for rows, _ in calls for r in rows]
    assert trained and not any(r['staged'] or r['label'] is None for r in trained)


def test_pooled_alarm_rows_weigh_as_much_as_points(monkeypatch):
    points, stretches = broad_world()
    grp = stuck.groups(stretches, set())
    calls = record_fit(monkeypatch)
    stuck.broad_crossfit(points, stretches, grp, set(), 'pooled')
    assert calls
    for rows, w in calls:
        assert w is not None and len(w) == len(rows)
        on_points = sum(x for r, x in zip(rows, w) if 'how' in r)
        on_alarms = sum(x for r, x in zip(rows, w) if 'how' not in r)
        assert any('how' not in r for r in rows) and math.isclose(on_points, on_alarms)


def test_today_s_fit_is_unchanged():
    rows = fitted_rows(80) + [frow('u', None, 3.0, at=1.0), {**frow('st', 'stuck', 3.0, at=2.0), 'staged': True}]
    a, b = stuck.fit(rows), stuck._fit_old(rows)
    la, lb = a.named_steps['logisticregression'], b.named_steps['logisticregression']
    assert np.array_equal(la.coef_, lb.coef_) and np.array_equal(la.intercept_, lb.intercept_)
    assert la.coef_.shape == (1, 18)


def test_repeated_splits_are_deterministic_and_exclude_final(monkeypatch):
    points, stretches = broad_world()
    fin = {'sess0', 'sess1'}
    a = stuck.repeated(points, stretches, fin, splits=3)
    calls = record_fit(monkeypatch)
    b = stuck.repeated(points, stretches, fin, splits=3)
    assert a == b
    assert calls and all(fin.isdisjoint(r['session'] for r in rows) for rows, _ in calls)
    assert set(a) >= {'baseline', 'broad', 'difference'}
    assert set(a['broad']['claude']) == {'mean', 'min', 'max'}


def test_broad_prints_no_session_ids(tmp_path, capsys):
    points, stretches = broad_world()
    grp = stuck.groups(stretches, {'sess0'})
    for name, rows in [('p', points), ('s', stretches)]:
        (tmp_path / f'{name}.jsonl').write_text(''.join(json.dumps(r) + '\n' for r in rows))
    (tmp_path / 'g.json').write_text(json.dumps({'groups': grp, 'gate': {}}))
    (tmp_path / 'tp.jsonl').write_text(json.dumps({'session': 'sess0'}) + '\n')
    state = tmp_path / 'state'
    assert stuck.main(['broad', str(tmp_path / 'p.jsonl'), str(tmp_path / 's.jsonl'), '--groups', str(tmp_path / 'g.json'),
                       '--test-public', str(tmp_path / 'tp.jsonl'), '--state', str(state), '--splits', '2']) == 0
    out = capsys.readouterr().out
    assert not re.search(r'sess\d', out) and 'auroc' in out  # ids are sess<n>; 'sessions' is a count key
    for name in ['oof-broad.jsonl', 'oof-pooled.jsonl', 'oof-broad-gbm.jsonl', 'broad.json']:
        assert stat.S_IMODE(os.stat(state / name).st_mode) == 0o600
    b = json.loads((state / 'broad.json').read_text())
    assert {'counts', 'validity', 'recipes', 'repeated'} <= set(b)
    assert json.dumps(b) in out


# --- resumed copies: sessions sharing a turn point are one session for every split ---

def twin(rows, session, copy):
    return [{**r, 'session': copy} for r in rows if r['session'] == session]


def test_resumed_copies_end_in_one_group():
    pts = [point('a', 'stuck', 1.0, at=5.0), point('b', 'stuck', 1.0, at=5.0), point('c', 'stuck', 1.0, at=5.0, how='x'),
           point('c', 'progress', 3.0, at=6.0), point('d', 'progress', 3.0, at=6.0), point('e', 'stuck', 7.0, at=9.0)]
    pts[2]['kind'] = 'codex'  # same time and features, other kind: not a copy
    comp = stuck.resumed_components(pts)
    assert set(comp) == {'a', 'b', 'c', 'd'}
    assert comp['a'] == comp['b'] == min('ab', key=stuck._h) and comp['c'] == comp['d'] == min('cd', key=stuck._h)
    grp = {'a': '1', 'b': '2', 'c': '3', 'd': '4', 'e': '0'}
    m = stuck.merged_groups(grp, pts, set())
    assert m['a'] == m['b'] == grp[comp['a']] and m['c'] == m['d'] == grp[comp['c']] and m['e'] == '0'
    assert grp == {'a': '1', 'b': '2', 'c': '3', 'd': '4', 'e': '0'}  # the input is not changed


def test_a_component_with_a_final_member_is_final_everywhere():
    pts = [point('a', 'stuck', 1.0, at=5.0), point('b', 'stuck', 1.0, at=5.0), point('b', 'progress', 2.0, at=6.0),
           point('c', 'progress', 2.0, at=6.0)]
    assert len(set(stuck.resumed_components(pts).values())) == 1  # a-b and b-c chain into one
    for grp, final in [({'a': '1', 'b': '2', 'c': 'final'}, set()), ({'a': '1', 'b': '2'}, {'c'})]:
        m = stuck.merged_groups(grp, pts, final)
        assert all(stuck.group_of(s, m, final) == 'final' for s in 'abc')


def test_repeated_never_splits_a_component_and_drops_group_final_sessions(monkeypatch):
    points, stretches = broad_world()
    pairs = [(f'sess{i}', f'copy{i}') for i in range(10)]
    for s, c in pairs:
        points += twin(points, s, c)
        stretches += twin(stretches, s, c)
    grp = {**stuck.groups(stretches, set()), 'sess20': 'final'}
    points += twin(points, 'sess21', 'pubcopy')
    calls = record_fit(monkeypatch)
    stuck.repeated(points, stretches, {'sess21'}, splits=4, groups=grp)
    assert calls
    for rows, _ in calls:
        trained = {r['session'] for r in rows}
        assert all((s in trained) == (c in trained) for s, c in pairs)
        assert trained.isdisjoint({'sess20', 'sess21', 'pubcopy'})


def test_broad_merges_resumed_copies_before_every_use(tmp_path, monkeypatch, capsys):
    points, stretches = broad_world()
    points += twin(points, 'sess0', 'copy0')
    stretches += twin(stretches, 'sess0', 'copy0')
    grp = stuck.groups(stretches, {'sess0'})
    assert grp['copy0'] != 'final'
    for name, rows in [('p', points), ('s', stretches)]:
        (tmp_path / f'{name}.jsonl').write_text(''.join(json.dumps(r) + '\n' for r in rows))
    (tmp_path / 'g.json').write_text(json.dumps({'groups': grp, 'gate': {}}))
    (tmp_path / 'tp.jsonl').write_text(json.dumps({'session': 'sess0'}) + '\n')
    calls = record_fit(monkeypatch)
    assert stuck.main(['broad', str(tmp_path / 'p.jsonl'), str(tmp_path / 's.jsonl'), '--groups', str(tmp_path / 'g.json'),
                       '--test-public', str(tmp_path / 'tp.jsonl'), '--state', str(tmp_path / 'state'), '--splits', '2']) == 0
    assert calls and all('copy0' not in {r['session'] for r in rows} for rows, _ in calls)
    for recipe in ('broad', 'pooled', 'broad-gbm'):
        oof = [json.loads(l) for l in (tmp_path / 'state' / f'oof-{recipe}.jsonl').read_text().splitlines()]
        assert 'copy0' not in {r['session'] for r in oof}


def test_groups_with_points_writes_the_merged_map(tmp_path, capsys):
    points, stretches = broad_world()
    pairs = [(f'sess{i}', f'copy{i}') for i in range(10)]
    for s, c in pairs:
        points += twin(points, s, c)
        stretches += twin(stretches, s, c)
    for name, rows in [('p', points), ('s', stretches)]:
        (tmp_path / f'{name}.jsonl').write_text(''.join(json.dumps(r) + '\n' for r in rows))
    (tmp_path / 'tp.jsonl').write_text('')
    raw = stuck.groups(stretches, set())
    assert any(raw[s] != raw[c] for s, c in pairs)
    args = ['groups', str(tmp_path / 's.jsonl'), '--test-public', str(tmp_path / 'tp.jsonl'), '--state', str(tmp_path / 'st')]
    stuck.main(args + ['--points', str(tmp_path / 'p.jsonl')])
    got = json.loads((tmp_path / 'st' / 'groups.json').read_text())['groups']
    assert all(got[s] == got[c] for s, c in pairs) and got == stuck.merged_groups(raw, points, set())
    assert stat.S_IMODE(os.stat(tmp_path / 'st' / 'groups.json').st_mode) == 0o600
    assert not re.search(r'(sess|copy)\d', capsys.readouterr().out)
