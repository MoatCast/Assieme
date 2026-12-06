import json
import os
import stat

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
