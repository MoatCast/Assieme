import json

import ladder
import record


def term(address, kind, status, status_ms, screen):
    return {'address': address, 'kind': kind, 'state': 'running', 'status': status, 'status_ms': status_ms, 'screen': screen}


def row(t, *terms, agent_processes=0):
    return {'t': t, 'agent_processes': agent_processes, 'terminals': list(terms)}


def signal(at_ms, type_, terminal='a', session='s1', **fields):
    return {'at_ms': at_ms, 'terminal': terminal, 'session': session, 'event': {'type': type_, **fields}}


def test_permission_request_has_no_offset():
    assert ladder.hook_label({'state': 'blocked'}, 'claude') == ('asking', 0)
    assert ladder.hook_label('idle', 'claude') == ('idle', 0)


def test_notification_offsets_when_part_1_records_them():
    assert ladder.hook_label({'state': 'blocked', 'event': 'permission_prompt'}, 'claude') == ('asking', 6)
    assert ladder.hook_label({'state': 'idle', 'event': 'idle_prompt'}, 'claude') == ('idle', 60)
    assert ladder.hook_label({'state': 'idle', 'event': 'unknown_type'}, 'claude') is None
    assert ladder.hook_label(None, 'claude') is None


def test_only_claude_and_codex_hooks_label_screens():
    assert ladder.hook_label({'state': 'blocked'}, 'codex') == ('asking', 0)
    for kind in ('gemini', 'opencode', 'cursor', 'antigravity', None):
        assert ladder.hook_label('idle', kind) is None   # hooks set the word, but no delay is measured
    assert ladder.events([row(100, term('a', 'gemini', 'idle', 100_000, 'done'))]) == []


def test_event_takes_the_screen_at_the_event_not_6_s_before():
    rs = [row(100, term('a', 'claude', 'working', 90_000, 'before')),
          row(105, term('a', 'claude', {'state': 'blocked'}, 105_000, 'prompt'))]
    [e] = [e for e in ladder.events(rs) if e['label'] == 'asking']
    assert e['screen'] == 'prompt' and e['source'] == 'hook' and e['candidates'] == ['asking']


def test_sessions_split_on_a_long_gap():
    rs = [row(0, term('a', 'claude', None, None, 'x')), row(5, term('a', 'claude', None, None, 'y')),
          row(1000, term('a', 'claude', None, None, 'z'))]
    ids = ladder.session_ids(rs)
    assert ids[('a', 0)] == ids[('a', 5)] == 'a@0' and ids[('a', 1000)] == 'a@1000'


def test_old_recording_still_builds():
    rs = [row(100, term('a', 'codex', 'idle', 100_000, 'done'))]  # no event, no versions, no brain_children
    [e] = ladder.events(rs)
    assert e['version'] is None and e['label'] == 'idle'


def test_a_state_word_with_no_hook_signal_is_not_a_label():
    def rec(*signals):
        r = row(100, term('a', 'claude', 'idle', 100_000, 'done'))
        r['signals'] = list(signals)
        return [r]
    stop = lambda at, terminal='a': {'at_ms': at, 'terminal': terminal, 'session': 's1',
                                     'event': {'type': 'stop', 'last_message': None}}
    assert ladder.events(rec()) == []                  # the word alone, as printed text could set it
    assert ladder.events(rec(stop(97_000))) == []      # a signal too far from the word
    assert ladder.events(rec(stop(99_500, 'b'))) == [] # another terminal's signal
    prompt = {'at_ms': 99_500, 'terminal': 'a', 'session': 's1', 'event': {'type': 'prompt'}}
    assert ladder.events(rec(prompt)) == []            # a signal that does not match the word
    [e] = ladder.events(rec(stop(99_500)))
    assert e['label'] == 'idle'
    original = rec()
    ladder.confirm(original)
    assert original[0]['terminals'][0]['status'] == 'idle'   # confirm copies, never changes its input


def test_only_the_notification_that_set_the_word_names_its_event():
    def rec(status_ms, *signals):
        r = row(200, term('a', 'claude', 'blocked', status_ms, 'prompt'))
        r['signals'] = list(signals)
        return [r]
    prompt = signal(106_000, 'notification', kind='permission_prompt')
    [t] = ladder.confirm(rec(106_500, prompt))[0]['terminals']
    assert ladder.hook_label(t['status'], 'claude') == ('asking', 6)
    # an old notification must not delay a word a later hook set
    [t] = ladder.confirm(rec(190_000, prompt, signal(189_900, 'permission', tool='Bash')))[0]['terminals']
    assert ladder.hook_label(t['status'], 'claude') == ('asking', 0)


def test_sticky_status_counts_only_inside_the_fresh_window():
    rs = [row(t, term('a', 'claude', 'idle', 100_000, 's')) for t in (100, 110, 115, 160)]
    c = ladder.coverage_table(rs)
    assert c['agents']['a'] == {'kind': 'claude', 'fresh': 2, 'samples': 4}
    assert c['kinds']['claude'] == {'fresh': 2, 'samples': 4}


def test_brain_children_are_not_agents_outside_assieme():
    core = '/Applications/Assieme.app/Contents/Resources/asm/Assieme Core.app/Contents/MacOS/assieme-core'
    ps = (f'  10     1 {core} brain --socket /s/brain.sock\n'
          '  11    10 /usr/local/bin/claude -p --output-format json --strict-mcp-config\n'
          '  14    10 /opt/homebrew/bin/codex exec --sandbox read-only --skip-git-repo-check -\n'
          '  12     1 /usr/local/bin/claude\n'
          '  13     1 /usr/local/bin/agy --settings {}\n')
    assert record.split_agents(ps) == ({'12': 'claude', '13': 'antigravity'}, ['11', '14'])


def test_outside_agents_are_counted_per_kind():
    r = row(0, term('a', 'claude', None, None, 's'), agent_processes=3)
    r['agent_kinds'] = {'claude': 2, 'gemini': 1}
    assert ladder.coverage_table([r])['outside'] == {'samples': 2, 'total': 3, 'kinds': {'claude': 1, 'gemini': 1}}


def test_coverage_prints_each_agent_each_kind_and_the_outside_ones(tmp_path, capsys):
    watch = tmp_path / 'w.jsonl'
    watch.write_text(json.dumps(row(100, term('a', 'gemini', 'idle', 100_000, 's'), agent_processes=1)) + '\n')
    ladder.coverage(str(watch))
    out = capsys.readouterr().out
    assert 'gemini: 0/1 samples: its hooks are not timed, so Claude labels its screens' in out
    assert 'a (gemini)' in out and 'outside Assieme: 0/1' in out


def test_versions_are_none_when_a_program_is_missing_or_fails(monkeypatch):
    monkeypatch.setattr(record, 'CLIS', (('ok', 'echo'), ('failing', 'false'), ('missing', 'no-such-program-x')))
    assert record.versions() == {'ok': '--version', 'failing': None, 'missing': None}
