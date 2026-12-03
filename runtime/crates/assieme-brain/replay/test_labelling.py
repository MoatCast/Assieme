import json
import os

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
    assert [r['screen'] for r in labelling.unlabelled_screens(rs)] == ['a word an agent printed', 'untimed']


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
    assert '(Codex)' in sent and 'Proceed {y/n}?' in sent and '{"states": ["idle"]}' in sent
    assert '--disallowedTools Edit Write NotebookEdit Bash Read' in (tmp_path / 'args').read_text()
    assert (tmp_path / 'cwd').read_text() == '' and (tmp_path / 'marker').read_text() == 'unset\n'
    stub.write_text('#!/bin/sh\necho \'{"states": ["idle"]}\'; exit 1\n')
    assert labelling.ask_claude('codex', 's') is None
    monkeypatch.setattr(labelling, 'CLAUDE_TIMEOUT', 0.2)
    stub.write_text('#!/bin/sh\nexec sleep 5\n')
    assert labelling.ask_claude('codex', 's') is None
    monkeypatch.setenv('PATH', str(tmp_path / 'empty'))
    assert labelling.ask_claude('codex', 's') is None
