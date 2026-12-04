import json
import os

import pytest

import ladder
import labelling
from test_ladder import row, term


def test_parse_states_reads_the_json_wrapper_and_drops_unknown_states():
    wrapped = json.dumps({'result': 'Sure: {"states": ["idle", "bogus", "asking", "idle"]}'})
    assert labelling.parse_states(wrapped) == ['asking', 'idle']
    assert labelling.parse_states('no json here') is None


def test_disagreement_or_a_multi_state_set_is_unsure():
    assert labelling.verdict([['idle']] * 3) == {'candidates': ['idle'], 'unsure': False, 'label': 'idle'}
    assert labelling.verdict([['idle'], ['idle'], ['failed']])['unsure']
    assert labelling.verdict([['asking', 'idle']] * 3) == {'candidates': ['asking', 'idle'], 'unsure': True, 'label': None}


def test_pick_varied_takes_one_screen_per_group():
    texts = ['Allow this command? [y/n] ' + str(i) for i in range(5)] + \
            ['Usage limit reached, resets at 4pm ' + str(i) for i in range(5)] + \
            ['$ cargo test\nrunning 12 tests ' + str(i) for i in range(5)]
    picked = labelling.pick_varied(texts, 3)
    assert len(picked) == 3 and {i // 5 for i in picked} == {0, 1, 2}


def test_failed_run_is_retried_not_unsure(tmp_path):
    watch = tmp_path / 'w.jsonl'
    watch.write_text(json.dumps(row(1, term('a', 'codex', None, None, 'screen one'))) + '\n')
    out = tmp_path / 'c.jsonl'
    assert labelling.claude_label(str(watch), str(out), run=lambda k, s: None) == 0
    assert labelling.claude_label(str(watch), str(out), run=lambda k, s: ['working']) == 1
    [r] = ladder.jsonl(str(out))
    assert r['label'] == 'working' and r['runs'] == [['working']] * 3 and r['source'] == 'claude'


def test_only_screens_no_confirmed_hook_labels_go_to_claude():
    printed = row(100, term('a', 'claude', 'idle', 100_000, 'a word an agent printed'))
    printed['signals'] = []                                     # no socket signal: not a hook fact
    rs = [printed,
          row(101, term('b', 'codex', 'idle', 101_000, 'hooked')),
          row(102, term('c', 'gemini', 'idle', 102_000, 'untimed')),
          row(103, term('d', 'codex', None, None, '  \n ')),
          row(104, term('e', 'codex', None, None, 'untimed'))]  # the same text again
    assert [r['text'] for r in labelling.unlabelled_screens(rs)] == ['a word an agent printed', 'untimed']


def test_claude_is_asked_on_stdin_with_no_tools_in_an_empty_folder(tmp_path, monkeypatch):
    stub = tmp_path / 'bin' / 'claude'
    stub.parent.mkdir()
    stub.write_text('#!/bin/sh\n'
                    f'cat > {tmp_path}/stdin; echo "$@" > {tmp_path}/args; ls -A > {tmp_path}/cwd\n'
                    f'echo "${{CLAUDECODE-unset}}" > {tmp_path}/marker\n'
                    '''echo '{"result": "{\\"states\\": [\\"asking\\"]}"}'\n''')
    stub.chmod(0o755)
    monkeypatch.setenv('PATH', f'{stub.parent}{os.pathsep}{os.environ["PATH"]}')
    monkeypatch.setenv('CLAUDECODE', '1')
    assert labelling.ask_claude('codex', 'Proceed {y/n}?') == ['asking']
    sent = (tmp_path / 'stdin').read_text()
    assert 'a terminal screen' in sent and '<screen>' in sent
    assert '(Codex)' in sent and 'Proceed {y/n}?' in sent and '{"states": ["idle"]}' in sent
    args = (tmp_path / 'args').read_text()  # echo prints the empty --tools value as a second space
    assert '--tools  --strict-mcp-config --no-session-persistence' in args and '--model haiku' in args
    assert '--effort low' in args
    assert (tmp_path / 'cwd').read_text() == '' and (tmp_path / 'marker').read_text() == 'unset\n'
    stub.write_text('#!/bin/sh\necho \'{"states": ["idle"]}\'; exit 1\n')
    assert labelling.ask_claude('codex', 's') is None
    monkeypatch.setattr(labelling, 'CLAUDE_TIMEOUT', 0.2)
    stub.write_text('#!/bin/sh\nexec sleep 5\n')
    assert labelling.ask_claude('codex', 's') is None
    monkeypatch.setenv('PATH', str(tmp_path / 'empty'))
    assert labelling.ask_claude('codex', 's') is None


def labels(n_per_cell, kinds=('claude', 'codex'), unsure=0):
    """Confident rows for each state and kind, plus unsure rows; ids are unique."""
    def one(i, kind, label, candidates):
        return {'id': i, 'kind': kind, 'session': 'a@0', 't': 0, 'text': f'screen {i}', 'label': label,
                'candidates': candidates, 'source': 'claude', 'version': None, 'unsure': label is None}
    rows = [one(f'{k}-{st}-{n}', k, st, [st]) for k in kinds for st in ladder.STATES for n in range(n_per_cell)]
    return rows + [one(f'unsure-{n}', kinds[0], None, ['asking', 'idle']) for n in range(unsure)]


def test_sample_is_stratified_and_deterministic():
    ls = labels(30, unsure=20)
    s = labelling.check_sample(ls)
    by_id = {r['id']: r for r in ls}
    assert all(sum(1 for i in s if by_id[i]['label'] == st and by_id[i]['kind'] == k) >= 10
               for st in ladder.STATES for k in ('claude', 'codex'))
    assert sum(by_id[i]['unsure'] for i in s) == 10
    assert len(s) == 2 * 6 * 10 + 10 + 36 and s == labelling.check_sample(ls)  # 10% of 360 confident


def test_pass_bar_is_on_the_upper_bound():
    assert labelling.error_bound(0, 60) < 0.15   # about 0.060
    assert labelling.error_bound(3, 20) > 0.15   # observed 15%, bound about 0.38
    assert labelling.error_bound(0, 0) is None


def test_kind_without_checks_does_not_pass():
    ls = labels(1)
    answers = [{'id': r['id'], 'kind': 'claude', 'owner': r['label'], 'hand': False} for r in ls if r['kind'] == 'claude']
    r = labelling.report(ls, answers)
    assert r['codex']['checked'] == 0 and not r['codex']['passed'] and not r['passed']
    assert 'codex: not checked: does not pass' in labelling.format_report(r)


def test_nothing_confident_never_passes():
    r = labelling.report(labels(0, unsure=3), [])
    assert not r['passed'] and not r['claude']['passed']
    assert 'claude: not checked: does not pass' in labelling.format_report(r)
    assert not labelling.report([], [])['passed']


def test_short_kinds_are_left_out_of_the_pass():
    ls = labels(30) + labels(2, kinds=('gemini',))
    answers = [{'id': r['id'], 'kind': r['kind'], 'owner': r['label'], 'hand': False} for r in ls]
    answers[-1]['owner'] = next(x for x in ladder.STATES if x != ls[-1]['label'])  # one gemini error
    r = labelling.report(ls, answers)
    assert r['short'] == ['gemini'] and not r['gemini']['passed'] and r['passed']
    assert 'left out of the pass' in labelling.format_report(r)


def test_check_resumes_and_stays_blind(tmp_path):
    ls = labels(1, kinds=('claude',))
    src = tmp_path / 'c.jsonl'
    src.write_text(''.join(json.dumps(r) + '\n' for r in ls))
    out, shown = tmp_path / 'k.jsonl', []
    keys = iter(['x', 'w', 'q'])  # an unknown key is asked again
    labelling.check(str(src), str(out), ask=lambda p: next(keys), show=shown.append)
    assert len(ladder.jsonl(str(out))) == 1
    keys = iter(['i'] * 20)
    labelling.check(str(src), str(out), ask=lambda p: next(keys), show=shown.append)
    ids = [a['id'] for a in ladder.jsonl(str(out))]
    assert len(ids) == len(set(ids)) == len(labelling.check_sample(ls))
    assert not any('candidates' in str(s) or "'label'" in str(s) for s in shown[:-1])


def test_hand_labelling_asks_only_the_unsure_screens(tmp_path):
    src = tmp_path / 'c.jsonl'
    src.write_text(''.join(json.dumps(r) + '\n' for r in labels(1, kinds=('claude',), unsure=12)))
    out, shown = tmp_path / 'k.jsonl', []
    labelling.check(str(src), str(out), only_unsure=True, ask=lambda p: 'a', show=shown.append)
    answers = ladder.jsonl(str(out))
    assert [a['id'] for a in answers] == sorted(f'unsure-{n}' for n in range(12))
    assert all(a['hand'] and a['owner'] == 'asking' for a in answers)
    assert "among Claude's choices on 12 of 12" in shown[-1]


def test_corrected_accuracy():
    assert labelling.corrected_accuracy(90, 100, 0, 100)[0] == pytest.approx(0.9)
    assert labelling.corrected_accuracy(90, 100, 10, 100)[0] == pytest.approx(1.0)   # agreement 1 - e means perfect
    p, lo, hi = labelling.corrected_accuracy(80, 100, 5, 100)
    assert 0 <= lo <= p <= hi <= 1
    assert labelling.corrected_accuracy(3, 4, 3, 4)[1:] == (0.0, 1.0)   # so few checks that Claude may be chance


def test_corrected_accuracy_refuses_when_claude_is_no_better_than_chance():
    with pytest.raises(ValueError, match='chance'):
        labelling.corrected_accuracy(3, 6, 5, 6)   # 5 wrong in 6, with 6 states


def exported(i, label, staged=False):
    """A row as `assieme ladder-export` writes it."""
    return {'id': i, 'kind': 'codex', 'session': 'r@0', 't': 0, 'text': f'pending call exec: make {i}', 'label': label,
            'candidates': [label] if label else [], 'source': 'log', 'version': None, 'subagent': False,
            'staged': staged}


def test_claude_label_reads_a_window(tmp_path, monkeypatch):
    stub = tmp_path / 'bin' / 'claude'
    stub.parent.mkdir()
    stub.write_text('#!/bin/sh\n'
                    f'cat >> {tmp_path}/stdin\n'
                    '''echo '{"states": ["working"]}'\n''')
    stub.chmod(0o755)
    monkeypatch.setenv('PATH', f'{stub.parent}{os.pathsep}{os.environ["PATH"]}')
    watch, moments, out = tmp_path / 'w.jsonl', tmp_path / 'm.jsonl', tmp_path / 'c.jsonl'
    watch.write_text('')
    moments.write_text(''.join(json.dumps(r) + '\n' for r in (exported('open', None, True), exported('known', 'idle'))))
    ladder.main(['claude-label', str(watch), str(out), '--moments', str(moments)])
    sent = (tmp_path / 'stdin').read_text()
    assert "a window of an AI coding agent's recent steps (Codex)" in sent and '<window>\npending call exec: make open' in sent
    assert 'terminal screen' not in sent and 'make known' not in sent  # a logged label is not asked again
    [r] = ladder.jsonl(str(out))
    assert (r['id'], r['label'], r['source'], r['staged']) == ('open', 'working', 'claude', True)


def test_check_with_moments_asks_only_about_them(tmp_path):
    rows = labels(1, kinds=('codex',))
    rows.append({**exported('open', None), 'label': 'working', 'candidates': ['working'], 'source': 'claude',
                 'unsure': False})
    src, moments, out = tmp_path / 'c.jsonl', tmp_path / 'm.jsonl', tmp_path / 'k.jsonl'
    src.write_text(''.join(json.dumps(r) + '\n' for r in rows))
    moments.write_text(json.dumps(exported('open', None)) + '\n')
    shown = []
    labelling.check(str(src), str(out), ask=lambda p: 'w', show=shown.append, moments=str(moments))
    assert [a['id'] for a in ladder.jsonl(str(out))] == ['open']
    assert any('pending call exec: make open' in str(s) for s in shown)
