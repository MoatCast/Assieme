import collections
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


def fact(i, kind, label, source='log', staged=False, **more):
    """A row of the frozen set."""
    return {'id': i, 'kind': kind, 'session': 'a@0', 't': 0, 'text': f'window {i}', 'label': label,
            'candidates': [label] if label else [], 'source': source, 'version': None, 'subagent': False,
            'staged': staged, 'public': False, **more}


def frozen(folder, rows):
    """A frozen set holding rows, spread over its files."""
    folder.mkdir()
    names = ('train', 'calibrate', 'test', 'test-public')
    for n, name in enumerate(names):
        (folder / f'{name}.jsonl').write_text(''.join(json.dumps(r) + '\n' for r in rows[n::len(names)]))
    return str(folder)


class Claude:
    """A stand-in for `ask_claude`: answers `says(id)`, or None, and keeps what it was asked."""
    def __init__(self, says=lambda i: ['working']):
        self.says, self.asked = says, []

    def __call__(self, kind, text, **kw):
        self.asked.append((kind, text, kw))
        return self.says(text.removeprefix('window ').removeprefix('screen '))


def test_check_asks_claude_a_stratified_sample_of_fact_labels_without_them(tmp_path):
    rows = [fact(f'cw{n}', 'claude', 'working') for n in range(70)]
    rows += [fact(f'ci{n}', 'claude', 'idle', source='hook') for n in range(10)]
    rows += [fact(f'xw{n}', 'codex', 'working') for n in range(65)]
    rows += [fact(f'cl{n}', 'claude', 'working', source='claude') for n in range(5)]  # Claude's own: never
    rows += [fact(f'st{n}', 'codex', 'stuck or looping', staged=True) for n in range(5)]  # staged: never
    rows += [fact(f'un{n}', 'claude', None) for n in range(5)]  # no label: never
    folder, claude = frozen(tmp_path / 'set', rows), Claude()
    out = tmp_path / 'check.jsonl'
    labelling.check(str(out), folder, run=claude, show=lambda line: None)
    answers = ladder.jsonl(str(out))
    cells = collections.Counter(f"{a['fact']}|{a['kind']}" for a in answers)
    assert cells == {'working|claude': 60, 'idle|claude': 10, 'working|codex': 60}
    assert len(claude.asked) == 130 * labelling.CLAUDE_RUNS
    asked = {text for _, text, _ in claude.asked}
    assert not any(t.split()[-1][:2] in ('cl', 'st', 'un') for t in asked)
    # blind: Claude gets the kind and the window only, worded as a window
    assert all(kw == {'window': True} for _, _, kw in claude.asked)
    assert not any('text' in a for a in answers)  # no window text is kept
    again = tmp_path / 'again.jsonl'
    labelling.check(str(again), folder, run=Claude(), show=lambda line: None)
    assert sorted(a['id'] for a in ladder.jsonl(str(again))) == sorted(a['id'] for a in answers)


def test_a_recorded_screen_is_asked_as_a_screen(tmp_path):
    folder, claude = frozen(tmp_path / 'set', [fact('s', 'claude', 'idle', screen=True)]), Claude()
    labelling.check(str(tmp_path / 'c.jsonl'), folder, run=claude, show=lambda line: None)
    assert {kw.get('window', False) for _, _, kw in claude.asked} == {False}


def test_check_resumes_and_retries_what_claude_did_not_answer(tmp_path):
    folder = frozen(tmp_path / 'set', [fact(f'cw{n}', 'claude', 'working') for n in range(5)])
    out = tmp_path / 'check.jsonl'
    labelling.check(str(out), folder, run=Claude(lambda i: None if i == 'cw3' else ['working']), show=lambda line: None)
    assert sorted(a['id'] for a in ladder.jsonl(str(out))) == ['cw0', 'cw1', 'cw2', 'cw4']
    claude = Claude()
    labelling.check(str(out), folder, run=claude, show=lambda line: None)
    assert {text for _, text, _ in claude.asked} == {'window cw3'}
    assert len(ladder.jsonl(str(out))) == 5


def test_pass_bar_is_on_the_upper_bound():
    assert labelling.error_bound(0, 60) < 0.15   # about 0.060
    assert labelling.error_bound(3, 20) > 0.15   # observed 15%, bound about 0.38
    assert labelling.error_bound(0, 0) is None


def answers(cell, wrong, checked=60, available=None, says='idle'):
    state, kind = cell.split('|')
    return [{'id': f'{cell}{n}', 'kind': kind, 'fact': state, 'available': available or checked,
             'candidates': [says] if n < wrong else [state], 'label': says if n < wrong else state, 'unsure': False}
            for n in range(checked)]


def test_a_cell_passes_on_the_upper_bound_of_claudes_error():
    r = labelling.report(answers('working|claude', 3) + answers('idle|claude', 4, says='working'))
    assert r['cells']['working|claude']['verdict'] == 'passes'   # bound 13.9%
    assert r['cells']['idle|claude']['verdict'] == 'fails'       # bound 16.2%
    assert r['failing'] == ['idle|claude'] and not r['passed']
    assert labelling.report(answers('working|claude', 3))['passed']


def test_an_unsure_answer_is_wrong_only_when_it_leaves_the_fact_out():
    rows = answers('working|codex', 0)
    rows[0].update(candidates=['working', 'stuck or looping'], label=None, unsure=True)
    rows[1].update(candidates=['idle', 'asking'], label=None, unsure=True)
    c = labelling.report(rows)['cells']['working|codex']
    assert (c['wrong'], c['unsure'], c['checked']) == (1, 2, 60)


def test_short_cells_and_kinds_are_shown_but_left_out_of_the_pass():
    rows = answers('working|claude', 0) + answers('failed|claude', 5, checked=7) + answers('idle|gemini', 1, checked=3)
    rows += answers('idle|claude', 0, checked=20, available=200)  # a run that stopped part way
    r = labelling.report(rows)
    verdicts = {cell: c['verdict'] for cell, c in r['cells'].items()}
    assert verdicts == {'working|claude': 'passes', 'failed|claude': 'short', 'idle|gemini': 'short',
                        'idle|claude': 'unfinished'}
    assert r['failing'] == [] and r['left_out'] == ['gemini'] and r['passed']
    text = labelling.format_report(r)
    assert 'failed|claude: 5 wrong of 7' in text and 'left out of the pass' in text
    assert 'gemini' in text and 'lower bound' in text
    assert not labelling.report([])['passed']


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
