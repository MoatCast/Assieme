import json
import os

import pytest

import labelling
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
    assert e['text'] == 'prompt' and e['source'] == 'hook' and e['candidates'] == ['asking']


def test_sessions_split_on_a_long_gap():
    rs = [row(0, term('a', 'claude', None, None, 'x')), row(5, term('a', 'claude', None, None, 'y')),
          row(1000, term('a', 'claude', None, None, 'z'))]
    ids = ladder.session_ids(rs)
    assert ids[('a', 0)] == ids[('a', 5)] == 'a@0' and ids[('a', 1000)] == 'a@1000'


def test_a_side_agent_in_the_same_terminal_does_not_split_the_session():
    # s1 is the agent; m is Codex's memory agent, prompted at 20 s while s1 goes on; s2 is a real /new at 60 s
    signals = [signal(0, 'prompt'), signal(20_000, 'prompt', session='m'), signal(25_000, 'tool_done', session='m'),
               signal(30_000, 'tool_done'), signal(60_000, 'prompt', session='s2')]
    arrived = lambda t: [s for s in signals if t <= s['at_ms'] / 1000 < t + 10]
    rs = [{**row(t, term('a', 'codex', None, None, str(t))), 'signals': arrived(t)} for t in range(0, 80, 10)]
    ids = ladder.session_ids(rs)
    assert {ids[('a', t)] for t in range(0, 60, 10)} == {'a@0'}
    assert ids[('a', 60)] == ids[('a', 70)] != 'a@0'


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


def test_split_is_by_whole_session_in_time_order():
    starts = {f's{i}': float(i) for i in range(10)}
    sp = ladder.split_sessions(dict(reversed(list(starts.items()))))
    assert [sp[f's{i}'] for i in range(10)] == ['train'] * 6 + ['calibrate'] * 2 + ['test'] * 2
    assert ladder.split_sessions({'only': 1.0}) == {'only': 'test'}


def test_short_cells_go_to_the_person():
    counts = {'train': {'idle|codex': 100, 'failed|codex': 99, 'idle|gemini': 3},
              'calibrate': {'idle|codex': 100, 'failed|codex': 50, 'idle|gemini': 1},
              'test': {'idle|codex': 30, 'failed|codex': 50, 'idle|gemini': 2}}
    assert ladder.short_cells(counts) == ['failed|codex', 'idle|gemini']


def write(path, rows):
    path.write_text(''.join(json.dumps(r) + '\n' for r in rows))
    return str(path)


def claude_row(screen, start, label):
    return {'id': ladder.text_id(screen), 'kind': 'codex', 'session': f'a@{start}', 't': start, 'text': screen,
            'label': label, 'candidates': [label] if label else ['asking', 'idle'], 'source': 'claude', 'version': None,
            'unsure': label is None, 'runs': []}


def read_set(folder):
    return {f: ladder.jsonl(str(folder / f'{f}.jsonl')) for f in ('train', 'calibrate', 'test', 'unsure')}


def test_same_screen_lands_in_one_split_only(tmp_path):
    # two sessions of address 'a' (gap > SESSION_GAP), both showing the screen 'same', hook-labelled idle
    watch = write(tmp_path / 'w.jsonl', [row(t, term('a', 'claude', 'idle', t * 1000, 'same')) for t in (100, 1000)])
    m = ladder.testset(watch, str(tmp_path / 'none1'), str(tmp_path / 'none2'), str(tmp_path / 'set'))
    rows = [r for rs in read_set(tmp_path / 'set').values() for r in rs]
    assert [r['text'] for r in rows].count('same') == 1
    assert all(r['screen'] for r in rows)  # a recorded screen, asked as one by the fact check
    assert m['counts']['test']['idle|claude'] + m['counts']['train']['idle|claude'] == 1
    assert m['counts']['calibrate']['failed|claude'] == 0 and 'idle|claude' in m['short_cells']
    assert set(m['inputs']) == {watch}   # missing label files count as empty


def test_unsure_rows_go_by_split_and_claudes_confident_ones_stay_out_of_test(tmp_path):
    # one session only (all test): a Claude-unsure row goes to unsure.jsonl, a confident one stays out of test
    watch = write(tmp_path / 'w.jsonl', [])
    claude = write(tmp_path / 'c.jsonl', [claude_row('unclear', 1, None), claude_row('kept', 1, 'working')])
    ladder.testset(watch, claude, str(tmp_path / 'none'), str(tmp_path / 'set'))
    got = read_set(tmp_path / 'set')
    assert [r['text'] for r in got['unsure']] == ['unclear'] and not got['test'] and not got['train']


def test_a_cell_failing_the_fact_check_loses_claudes_labels_from_train(tmp_path):
    rows = [claude_row('says working', 0, 'working'), claude_row('says idle', 0, 'idle'),
            {**claude_row('working or idle', 0, None), 'candidates': ['working', 'idle']},
            {**claude_row('asking or idle', 0, None), 'candidates': ['asking', 'idle']}]
    (tmp_path / 'pools.json').write_text(json.dumps({'a@0': 'train'}))
    said = ['idle'] * 10 + ['working'] * 50  # 10 wrong of 60
    wrong = [{'id': f'f{n}', 'kind': 'codex', 'fact': 'working', 'available': 900, 'candidates': [state],
              'label': state, 'unsure': False} for n, state in enumerate(said)]
    m = ladder.testset(write(tmp_path / 'w.jsonl', []), write(tmp_path / 'c.jsonl', rows),
                       write(tmp_path / 'k.jsonl', wrong), str(tmp_path / 'set'), pools=str(tmp_path / 'pools.json'))
    assert sorted(r['text'] for r in read_set(tmp_path / 'set')['train']) == ['asking or idle', 'says idle']
    assert m['fact_check'] == {'working|codex': 'fails'} and m['claude_left_out'] == 2


def test_each_agent_kind_splits_on_its_own(tmp_path):
    # five old Claude Code sessions, then five newer Codex ones: Codex still gets training sessions
    rows = [{**claude_row(f'{kind} {i}', start + i, 'working'), 'kind': kind, 'session': f'{kind}@{start + i}'}
            for kind, start in (('claude', 0), ('codex', 100)) for i in range(5)]
    ladder.testset(write(tmp_path / 'w.jsonl', []), write(tmp_path / 'c.jsonl', rows), str(tmp_path / 'none'),
                   str(tmp_path / 'set'))
    got = read_set(tmp_path / 'set')
    for kind in ('claude', 'codex'):
        assert [r['text'] for r in got['train'] if r['kind'] == kind] == [f'{kind} {i}' for i in range(3)]


def test_train_keeps_unsure_rows_and_calibrate_drops_them(tmp_path):
    claude = write(tmp_path / 'c.jsonl', [claude_row(f'unclear {i}', i, None) for i in range(5)])  # 3 / 1 / 1
    ladder.testset(write(tmp_path / 'w.jsonl', []), claude, str(tmp_path / 'none'), str(tmp_path / 'set'))
    got = {name: [r['text'] for r in rs] for name, rs in read_set(tmp_path / 'set').items()}
    assert got == {'train': ['unclear 0', 'unclear 1', 'unclear 2'], 'calibrate': [], 'test': [], 'unsure': ['unclear 4']}


def test_calibrate_and_test_hold_no_claude_labels(tmp_path):
    claude = write(tmp_path / 'c2.jsonl', [claude_row(f'seen {i}', i, 'working') for i in range(5)])  # 3 / 1 / 1
    ladder.testset(write(tmp_path / 'w2.jsonl', []), claude, str(tmp_path / 'none'), str(tmp_path / 's2'))
    got = read_set(tmp_path / 's2')
    assert not got['calibrate'] and not got['test'] and len(got['train']) == 3


def test_testset_is_frozen(tmp_path):
    watch = write(tmp_path / 'w.jsonl', [row(100, term('a', 'claude', 'idle', 100_000, 'done'))])
    args = (watch, str(tmp_path / 'none1'), str(tmp_path / 'none2'), str(tmp_path / 'set'))
    m = ladder.testset(*args)
    before = {p.name: p.read_bytes() for p in (tmp_path / 'set').iterdir()}
    assert set(before) == {*m['files'], 'manifest.json'} and before['finished-work.jsonl'] == b''
    with pytest.raises(SystemExit, match='frozen'):
        ladder.testset(*args)
    assert {p.name: p.read_bytes() for p in (tmp_path / 'set').iterdir()} == before


def test_a_mistyped_recording_path_freezes_nothing(tmp_path):
    with pytest.raises(SystemExit, match='no recording'):
        ladder.testset(str(tmp_path / 'typo'), 'none1', 'none2', str(tmp_path / 'set'))
    assert not (tmp_path / 'set').exists()


def moment(text, start, label, staged=False):
    """A row as `assieme ladder-export` writes it."""
    return {'id': ladder.text_id(text), 'kind': 'codex', 'session': f'rollout-{start}@{start}', 't': start, 'text': text,
            'label': label, 'candidates': [label] if label else [], 'source': 'log', 'version': '0.169.0',
            'subagent': False, 'staged': staged}


def build(tmp_path, moments, claude=(), name='set'):
    ladder.main(['testset', write(tmp_path / 'w.jsonl', []), write(tmp_path / 'c.jsonl', claude), str(tmp_path / 'none'),
                 str(tmp_path / name), '--moments', write(tmp_path / 'm.jsonl', moments)])
    return {f: [(r['text'], r['source']) for r in rs] for f, rs in read_set(tmp_path / name).items()}


def test_a_log_moment_calibrates_like_a_hook_moment(tmp_path):
    moments = [moment(f'seen {i}', i, 'working') for i in range(5)] + [moment('not labelled yet', 2, None)]
    claude = [claude_row('seen 0', 0, 'idle')]  # the log's fact outranks Claude's word for the same text
    got = build(tmp_path, moments, claude)
    assert got == {'train': [('seen 0', 'log'), ('seen 1', 'log'), ('seen 2', 'log')],
                   'calibrate': [('seen 3', 'log')], 'test': [('seen 4', 'log')], 'unsure': []}
    manifest = json.loads((tmp_path / 'set' / 'manifest.json').read_text())
    assert str(tmp_path / 'm.jsonl') in manifest['inputs']


def test_a_staged_moment_trains_only_and_moves_no_boundary(tmp_path):
    moments = [moment(f'seen {i}', i, 'working') for i in range(5)]
    moments += [moment(f'staged {i}', 100 + i, 'failed', staged=True) for i in range(5)]
    unsure = {**claude_row('staged unsure', 200, None), 'staged': True}
    got = build(tmp_path, moments, [unsure])
    assert [t for t, _ in got['calibrate']] == ['seen 3'] and [t for t, _ in got['test']] == ['seen 4']
    assert [t for t, _ in got['train']] == ['seen 0', 'seen 1', 'seen 2', *[f'staged {i}' for i in range(5)],
                                            'staged unsure']
    assert not got['unsure']


def test_a_screen_from_a_staged_folder_trains_only(tmp_path):
    staged = {**term('b', 'claude', 'idle', 900_000, 'staged screen'),
              'cwd': os.path.join(record.HOME, '.local/share/assieme-dev/staged/limit/repo')}
    real = {**term('a', 'claude', 'idle', 100_000, 'real screen'), 'cwd': '/work/repo'}
    watch = write(tmp_path / 'w.jsonl', [row(100, real), row(900, staged)])
    ladder.testset(watch, str(tmp_path / 'none1'), str(tmp_path / 'none2'), str(tmp_path / 'set'))
    got = read_set(tmp_path / 'set')
    assert [(r['text'], r['staged']) for r in got['train'] if r['staged']] == [('staged screen', True)]
    assert not any(r['staged'] for name in ('calibrate', 'test', 'unsure') for r in got[name])
    [first, second] = labelling.unlabelled_screens([row(500, real), row(1500, staged)])
    assert (first['staged'], second['staged']) == (False, True)


def test_a_recording_keeps_each_terminals_folder(tmp_path, monkeypatch):
    terminal = {'address': 't1', 'labels': {'assieme.kind': 'codex'}, 'state': 'live', 'cwd': '/work/repo'}
    monkeypatch.setattr(record, 'versions', dict)
    monkeypatch.setattr(record, 'agent_pids', lambda: (None, {}, 0))
    monkeypatch.setattr(record, 'core', lambda method, **kw: {'terminals': [terminal], 'text': 'screen'})
    monkeypatch.setattr(record, 'brain', lambda method, **kw: None)

    def stop(seconds):
        raise KeyboardInterrupt

    monkeypatch.setattr(record.time, 'sleep', stop)
    with pytest.raises(KeyboardInterrupt):
        record.watch(60, str(tmp_path / 'w.jsonl'))
    [written] = ladder.jsonl(str(tmp_path / 'w.jsonl'))
    assert written['terminals'][0]['cwd'] == '/work/repo'


def test_a_mistyped_moments_path_freezes_nothing(tmp_path):
    with pytest.raises(SystemExit, match='no moments'):
        ladder.testset(write(tmp_path / 'w.jsonl', []), 'none1', 'none2', str(tmp_path / 'set'),
                       moments=str(tmp_path / 'typo'))
    assert not (tmp_path / 'set').exists()


def test_a_session_keeps_its_pool_when_the_set_is_rebuilt(tmp_path):
    old = [moment(f'old {i}', i, 'working') for i in range(5)]
    new = [moment(f'new {i}', 100 + i, 'working') for i in range(5)]
    pools, none = str(tmp_path / 'pools.json'), str(tmp_path / 'none')
    ladder.testset(write(tmp_path / 'w.jsonl', []), none, none, str(tmp_path / 'a'),
                   moments=write(tmp_path / 'm1.jsonl', old), pools=pools)
    ladder.testset(write(tmp_path / 'w.jsonl', []), none, none, str(tmp_path / 'b'),
                   moments=write(tmp_path / 'm2.jsonl', old + new), pools=pools)
    a, b = read_set(tmp_path / 'a'), read_set(tmp_path / 'b')
    for name in ladder.SPLITS:
        # the first build's pools are kept; only the new sessions are split, among themselves
        assert sorted(r['text'] for r in b[name] if r['text'].startswith('old')) == sorted(r['text'] for r in a[name])
    assert [r['text'] for r in b['test']] == ['old 4', 'new 4']


def test_the_commands_write_files_only_the_owner_can_read(tmp_path):
    before = os.umask(0o022)
    try:
        ladder.main(['testset', write(tmp_path / 'w.jsonl', []), str(tmp_path / 'none'), str(tmp_path / 'none'),
                     str(tmp_path / 'set'), '--moments', write(tmp_path / 'm.jsonl', [moment('a', 1, 'working')])])
    finally:
        os.umask(before)
    assert oct(os.stat(tmp_path / 'set' / 'train.jsonl').st_mode & 0o777) == oct(0o600)


def test_public_moments_train_or_get_their_own_test_slice_never_calibrate(tmp_path):
    own = [moment(f'own {i}', i, 'working') for i in range(5)]
    public = [{**moment(f'public {i}', 100 + i, 'asking'), 'session': f'p{i}@{100 + i}'} for i in range(5)]
    none = str(tmp_path / 'none')
    ladder.testset(write(tmp_path / 'w.jsonl', []), none, none, str(tmp_path / 'set'),
                   moments=write(tmp_path / 'm.jsonl', own), public=write(tmp_path / 'p.jsonl', public))
    got = {**read_set(tmp_path / 'set'), 'test-public': ladder.jsonl(str(tmp_path / 'set' / 'test-public.jsonl'))}
    texts = lambda name: sorted(r['text'] for r in got[name])
    assert texts('test-public') == ['public 4']  # the newest public sessions, apart from the owner's test
    assert texts('train') == ['own 0', 'own 1', 'own 2', 'public 0', 'public 1', 'public 2', 'public 3']
    assert texts('calibrate') == ['own 3'] and texts('test') == ['own 4']  # the owner's split does not move
    inputs = json.loads((tmp_path / 'set' / 'manifest.json').read_text())['inputs']
    assert inputs[str(tmp_path / 'p.jsonl')] == ladder.sha256(str(tmp_path / 'p.jsonl'))


def test_an_unscored_loop_trains_through_its_candidates_and_never_calibrates_or_tests(tmp_path):
    both = ['working', 'stuck or looping']
    moments = [moment(f'seen {i}', i, 'working') for i in range(5)]
    moments += [{**moment(f'loop {i}', i, None), 'candidates': both} for i in range(5)]  # the same five sessions
    got = build(tmp_path, moments)
    assert [t for t, _ in got['train']] == ['seen 0', 'loop 0', 'seen 1', 'loop 1', 'seen 2', 'loop 2']
    assert got['calibrate'] == [('seen 3', 'log')] and got['test'] == [('seen 4', 'log')] and not got['unsure']
    assert all(r['candidates'] == both for r in ladder.jsonl(str(tmp_path / 'set' / 'train.jsonl')) if not r['label'])
    manifest = json.loads((tmp_path / 'set' / 'manifest.json').read_text())
    assert manifest['unscored'] == {'train': 3, 'left_out': 2}


def test_outcome_labels_follow_the_commit_record():
    def session(stem, agent='Claude Code', **n):
        return {'transcript_path': f'transcripts/{stem}.jsonl', 'agent': agent, 'agent_lines': 0.0,
                'human_modified': 0.0, 'human_removed': 0.0, 'total_committed': 0.0, 'files_touched_count': 0, **n}
    rows = [session('kept', agent_lines=10.0, total_committed=10.0, files_touched_count=1),
            session('edited', agent='Codex', agent_lines=10.0, human_modified=2.0, total_committed=12.0,
                    files_touched_count=1),
            session('trimmed', agent_lines=10.0, human_removed=1.0, total_committed=10.0, files_touched_count=1),
            session('dropped', files_touched_count=3),
            session('talk'),                                                  # no edits: no row
            session('other', agent='Gemini CLI', agent_lines=5.0, files_touched_count=1),
            session('unknown', agent_lines=None, total_committed=None, files_touched_count=2)]
    assert list(ladder.swe_chat_outcomes(rows)) == [
        {'session': 'kept', 'label': 'as_is'}, {'session': 'edited', 'label': 'changed'},
        {'session': 'trimmed', 'label': 'changed'}, {'session': 'dropped', 'label': 'not_committed'}]
