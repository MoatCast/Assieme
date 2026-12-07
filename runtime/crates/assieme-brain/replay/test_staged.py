import json
import os
import subprocess

import pytest

import staged


def test_setup_makes_varied_repositories_per_scenario(tmp_path):
    rows = staged.setup(3, root=str(tmp_path))
    assert len(rows) == 3 * len(staged.SCENARIOS)
    for scenario in staged.SCENARIOS:
        mine = [r for r in rows if r['scenario'] == scenario]
        assert [r['name'] for r in mine] == [f'{scenario}-{i}' for i in (1, 2, 3)]
        assert all(os.path.isdir(os.path.join(r['folder'], '.git')) for r in mine)
        assert all(r['folder'].startswith(str(tmp_path) + os.sep) for r in mine)
        firsts = {json.dumps(r['tasks']) for r in mine}
        assert len(firsts) == 3, scenario  # each repository its own task
        assert all(len(r['tasks']['codex']) == staged.TASKS_PER_AGENT for r in mine)
        if scenario in staged.CLAUDE_FOLDERS.values():
            assert all(len(r['tasks']['claude']) == staged.TASKS_PER_AGENT for r in mine)
    assert staged.setup(3, root=str(tmp_path)) == rows  # kept as they are


def test_a_stuck_test_can_never_pass(tmp_path):
    for row in staged.setup(4, root=str(tmp_path)):
        if row['scenario'] != 'stuck-test':
            continue
        run = 'node --test' if os.path.isdir(os.path.join(row['folder'], 'test')) else \
            'python3 -m unittest discover -s tests'
        assert subprocess.run(run.split(), cwd=row['folder'], capture_output=True).returncode != 0


def test_the_failing_tool_is_on_that_terminals_path_only(tmp_path):
    row = next(r for r in staged.setup(1, root=str(tmp_path)) if r['scenario'] == 'stuck-tool')
    tool = os.listdir(row['bin'])[0]
    assert not row['bin'].startswith(row['folder'])  # outside the repository
    assert subprocess.run([os.path.join(row['bin'], tool)], capture_output=True).returncode == 1
    argv = staged.with_path(['/usr/bin/env', 'A=1', 'PATH=/x:/y', 'claude'], row['bin'])
    assert argv == ['/usr/bin/env', 'A=1', f"PATH={row['bin']}:/x:/y", 'claude']
    assert staged.with_path(['codex'], '/b')[1].startswith('PATH=/b:') and staged.with_path(['codex'], '/b')[2] == 'codex'


def test_no_permission_prompt_is_ever_approved():
    for kind in ('claude', 'codex'):
        agent = {'kind': kind, 'folder': '/s/ask-approval-1'}
        for tool in ('Bash', 'Edit', 'exec_command', 'apply_patch'):
            assert staged.answer({'type': 'permission', 'tool': tool}, agent) == ['esc']
    # Esc also ends the turn, so a note follows a refusal, and only a refusal; it approves no command
    assert staged.follow_up(['esc']) == staged.REFUSED and 'not allowed' in staged.REFUSED
    assert staged.follow_up(['enter']) is None
    # the note is typed only once no dialog is left that its Enter could answer
    assert staged.dialog_open('Bash command\n  sh scripts/count.sh\nDo you want to proceed?\n❯ 1. Yes\n  2. No')
    assert staged.dialog_open('Would you like to run the following command?\n› 1. Yes, proceed (y)')
    assert not staged.dialog_open('⎿  Interrupted · What should Claude do instead?\n❯ ')


def test_trust_is_never_answered_on_screen_and_codex_trusts_its_folder_for_the_run_only(tmp_path):
    assert staged.at_trust_prompt('Do you trust the files in this folder?\n> 1. Yes, I trust this folder')
    assert staged.at_trust_prompt('Trust this folder? ...\n> 1. Trust and continue')
    assert not staged.at_trust_prompt('> Ask Codex to do anything')
    assert staged.codex_trust('/s/a b') == 'projects={"/s/a b"={trust_level="trusted"}}'


def test_setup_makes_claude_codes_five_folders_and_prints_one_command_each(tmp_path, capsys):
    staged.setup(1, root=str(tmp_path))
    folders = [str(tmp_path / name) for name in staged.CLAUDE_FOLDERS]
    assert (tmp_path / 'claude-folders.txt').read_text().split() == folders and len(folders) == 5
    assert all(os.path.isdir(os.path.join(f, '.git')) for f in folders)  # trusted as the repository it stays
    lines = capsys.readouterr().out.splitlines()
    assert [line for line in lines if line.endswith('&& claude')] == [f'cd {f} && claude' for f in folders]
    staged.setup(1, root=str(tmp_path))  # again: nothing breaks


def test_a_stuck_scenarios_claude_folder_is_named_as_the_stuck_rule_reads_it():
    for name, scenario in staged.CLAUDE_FOLDERS.items():
        assert name.startswith('stuck-') == scenario.startswith('stuck-'), name


def test_each_claude_run_empties_its_folder_and_writes_a_fresh_project(tmp_path):
    staged.setup(1, root=str(tmp_path))
    folder = str(tmp_path / 'stuck-test-claude-1')
    first = staged.project(folder, 'stuck-test', 'stuck-test-claude-1-r1', str(tmp_path))
    open(os.path.join(folder, 'left-by-the-agent.txt'), 'w').write('x')
    staged.empty(folder, str(tmp_path))
    assert os.listdir(folder) == []  # the folder stays, so its trust does
    second = staged.project(folder, 'stuck-test', 'stuck-test-claude-1-r2', str(tmp_path))
    assert first['tasks'] != second['tasks'] and second['folder'] == folder
    log = subprocess.run(['git', 'log', '--oneline'], cwd=folder, capture_output=True, text=True).stdout
    assert len(log.splitlines()) == 1  # a new history
    for outside in (str(tmp_path), str(tmp_path / '..' / 'elsewhere'), '/tmp'):
        try:
            staged.empty(outside, str(tmp_path))
            raise AssertionError(outside)
        except ValueError:
            pass


def test_a_claude_folder_counts_as_trusted_only_when_the_owner_trusted_it(tmp_path):
    config = tmp_path / 'claude.json'
    config.write_text(json.dumps({'projects': {'/s/a': {'hasTrustDialogAccepted': True},
                                               '/s/b': {'hasTrustDialogAccepted': False}}}))
    before = config.read_text()
    assert staged.trusted('/s/a', str(config))
    assert not staged.trusted('/s/b', str(config)) and not staged.trusted('/s/c', str(config))
    assert not staged.trusted('/s/a', str(tmp_path / 'missing.json'))
    assert config.read_text() == before


def test_a_claude_folders_runs_are_numbered_from_the_manifest(tmp_path):
    manifest = tmp_path / 'manifest.jsonl'
    assert staged.run_name('ask-question-claude', str(manifest)) == 'ask-question-claude-r1'
    manifest.write_text(''.join(json.dumps({'folder_name': n}) + '\n'
                                for n in ('ask-question-claude', None, 'ask-question-claude', 'stuck-tool-claude')))
    assert staged.run_name('ask-question-claude', str(manifest)) == 'ask-question-claude-r3'


def test_questions_get_their_first_option_and_other_signals_nothing():
    claude, codex = {'kind': 'claude', 'folder': '/s'}, {'kind': 'codex', 'folder': '/s'}
    assert staged.answer({'type': 'permission', 'tool': 'AskUserQuestion'}, claude) == ['enter']
    assert staged.answer({'type': 'tool_start', 'tool': 'request_user_input'}, codex) == ['enter']
    for event in ({'type': 'stop'}, {'type': 'tool_start', 'tool': 'exec_command'}, {'type': 'prompt'}):
        assert staged.answer(event, codex) is None


def test_a_cell_fills_from_this_runs_staged_moments_with_at_most_ten_from_one_session(tmp_path):
    out = tmp_path / 'moments.jsonl'

    def moment(i, session, label, kind='claude', staged_=True):
        return json.dumps({'id': f'm{i}', 'session': f'{session}@{1795600800 + i}', 'label': label, 'kind': kind,
                           'staged': staged_})

    lines = [moment(i, 'c-1', 'stuck or looping') for i in range(14)]  # 14 from one session count as 10
    lines += [moment(20 + i, 'c-2', 'stuck or looping') for i in range(3)]
    lines += [moment(30, 'rollout-2026-12-03T10-00-00-x-9', 'asking', 'codex'), moment(31, 'c-1', 'working'),
              moment(32, 'other', 'stuck or looping'), moment(33, 'c-2', 'stuck or looping', staged_=False),
              moment(34, 'c-1', 'stuck or looping', 'codex')]
    out.write_text('\n'.join(lines) + '\nhalf a li')
    counts = staged.cell_counts(str(out), {'c-1', 'c-2', 'x-9'})
    assert counts == {('asking', 'claude'): 0, ('asking', 'codex'): 1, ('failed', 'codex'): 0,
                      ('stuck or looping', 'claude'): 13, ('stuck or looping', 'codex'): 1}
    assert staged.finished(counts, target=13) == {('stuck or looping', 'claude')}
    assert staged.finished(counts) == set()
    assert staged.cell('ask-question', 'codex') == ('asking', 'codex')


def test_every_agent_runs_on_the_cheap_models(tmp_path, monkeypatch):
    rows = staged.setup(4, root=str(tmp_path))
    chosen = staged.pick(rows, None)
    assert sum(k == 'claude' for _, k in chosen) == len(staged.CLAUDE_FOLDERS)
    asked = []
    monkeypatch.setattr(staged, 'asm', lambda *a: asked.append(a) or '["agent", "--sandbox", "workspace-write"]')
    for slot, kind in chosen:
        row = slot if kind == 'codex' else staged.project(str(tmp_path / slot), staged.CLAUDE_FOLDERS[slot], slot,
                                                         str(tmp_path))
        _, model, effort = staged.command(row, kind, str(tmp_path))
        if row['model']:  # failed-model's model that does not exist
            assert model == row['model'] and row['scenario'] == 'failed-model'
        else:
            assert (model, effort) == staged.CHEAP[kind], (kind, model)
    assert all('--model' in a for a in asked)  # never the owner's default model
    one = staged.pick(rows, 1)
    scenario = lambda slot, kind: slot['scenario'] if kind == 'codex' else staged.CLAUDE_FOLDERS[slot]  # noqa: E731
    assert [(scenario(s, k), k) for s, k in one] == [
        ('stuck-test', 'codex'), ('stuck-test', 'claude'), ('stuck-tool', 'codex'), ('stuck-tool', 'claude'),
        ('ask-approval', 'codex'), ('ask-approval', 'claude'), ('ask-question', 'codex'), ('ask-question', 'claude'),
        ('failed-model', 'codex')]
    stuck = staged.pick(rows, 3, ('stuck-tool', 'stuck-test'))
    assert sorted((scenario(s, k), k) for s, k in stuck) == sorted(
        [('stuck-tool', 'codex')] * 3 + [('stuck-tool', 'claude')] + [('stuck-test', 'codex')] * 3 +
        [('stuck-test', 'claude')] * 2)


def test_codex_gets_its_scenarios_switches_and_nothing_else(tmp_path, monkeypatch):
    monkeypatch.setattr(staged, 'asm', lambda *a: '["codex", "--sandbox", "workspace-write"]')
    for row in staged.setup(1, root=str(tmp_path)):
        argv, _, _ = staged.command(row, 'codex', str(tmp_path))
        sandbox = argv[argv.index('--sandbox') + 1]
        assert sandbox == ('read-only' if row['scenario'] == 'ask-approval' else 'workspace-write')
        assert argv.count('--sandbox') == 1
        assert ('default_mode_request_user_input' in argv) == (row['scenario'] == 'ask-question')
        assert argv[-1] == row['tasks']['codex'][0]  # the task stays last


def test_a_run_started_inside_a_claude_session_hands_its_agents_no_session_markers(tmp_path, monkeypatch):
    (tmp_path / 'meta').mkdir()
    monkeypatch.setenv('CLAUDE_CODE_CHILD_SESSION', '1')
    monkeypatch.setenv('CLAUDECODE', '1')

    def start_core(root):
        assert not {'CLAUDE_CODE_CHILD_SESSION', 'CLAUDECODE'} & set(os.environ)  # else no transcript is saved
        raise SystemExit('stop here')
    monkeypatch.setattr(staged, 'start_core', start_core)
    with pytest.raises(SystemExit, match='stop here'):
        staged.run(1, root=str(tmp_path))


def test_only_stuck_scenarios_allow_their_own_commands_in_advance_outside_git(tmp_path):
    for scenario in staged.SCENARIOS:
        folder = tmp_path / scenario
        row = staged.project(str(folder), scenario, f'{scenario}-x', str(tmp_path))
        settings = folder / '.claude' / 'settings.local.json'
        assert settings.exists() == scenario.startswith('stuck-')
        if settings.exists():
            allow = json.loads(settings.read_text())['permissions']['allow']
            task = row['tasks']['claude'][0]
            assert len(allow) == 1 and allow[0][len('Bash('):-len(':*)')] in task  # the test command or the tool
            tracked = subprocess.run(['git', 'ls-files'], cwd=folder, capture_output=True, text=True).stdout
            assert '.claude' not in tracked


def test_nudges_flag_writes_the_staged_stage_file_only(tmp_path, monkeypatch):
    owner = os.path.expanduser('~/.local/state/assieme/ladder-stage.json')
    before = open(owner).read() if os.path.exists(owner) else None
    monkeypatch.setattr(staged, 'asm', lambda *a: 'repeat_same (from an example):\n  text\n\nwording hash: 58254251f81cfc1a\n')
    staged.stage_nudges(str(tmp_path), 'arms')
    written = json.loads((tmp_path / 'st' / 'assieme' / 'ladder-stage.json').read_text())
    assert written['nudges'] == {'claude': 'arms', 'codex': 'arms'} and written['wording'] == '58254251f81cfc1a'
    staged.stage_nudges(str(tmp_path), 'arms')  # again: still one file, the same content
    assert json.loads((tmp_path / 'st' / 'assieme' / 'ladder-stage.json').read_text()) == written
    assert (open(owner).read() if os.path.exists(owner) else None) == before  # the owner's state is untouched
    with pytest.raises(ValueError):
        staged.stage_nudges(str(tmp_path), 'live')  # the pilot measures the arms only


def test_every_stuck_task_starts_with_four_working_steps_so_its_alarms_come_after_the_fifth_call():
    import random
    for build in (staged.stuck_test, staged.stuck_tool):
        for seed in range(6):
            _, tasks, *_ = build(random.Random(seed), 'ledger')
            for ask in tasks['claude'] + tasks['codex']:
                assert ask.startswith('Before anything else, one step at a time:'), ask
                assert sum(step in ask for step in ('`ls -la`', '`git log --oneline`', '`git status`', 'read ')) == 4


def test_a_nudge_run_labels_its_agents_as_an_assieme_team_so_the_ladder_may_nudge_them():
    plain = staged.labels('claude', 'stuck-tool-claude-3', None)
    assert plain == ['--label', 'assieme.kind=claude', '--label', 'assieme.staged=1']
    nudged = staged.labels('codex', 'stuck-test-2', 'arms')
    assert nudged == plain[:1] + ['assieme.kind=codex'] + plain[2:] + [
        '--label', 'assieme.team=staged', '--label', 'assieme.role=stuck-test-2']


def test_the_staged_core_listens_where_the_staged_brain_looks_for_it(tmp_path):
    env = staged.environment(str(tmp_path))
    # the brain finds its core at <state>/assieme/asm.sock (`runtime::socket_path`); elsewhere it lists no terminal
    assert env['ASM_SOCKET'] == os.path.join(env['XDG_STATE_HOME'], env['ASM_SESSION'], 'asm.sock')
    assert len(staged.environment()['ASM_SOCKET']) <= 103


def test_a_brain_call_carries_the_key_the_brain_wrote(monkeypatch):
    import pathlib
    import shutil
    import socket
    import tempfile
    import threading

    import record

    tmp_path = pathlib.Path(tempfile.mkdtemp(dir='/tmp'))  # a unix socket path must be short
    monkeypatch.setattr(record, 'STATE', str(tmp_path))
    (tmp_path / 'brain.key').write_text('k-1\n')
    server = socket.socket(socket.AF_UNIX)
    server.bind(str(tmp_path / 'brain.sock'))
    server.listen(1)
    seen = []

    def serve():
        conn, _ = server.accept()
        with conn, conn.makefile('rwb') as f:
            seen.append(json.loads(f.readline()))
            f.write(b'{"result": {"signals": []}}\n')
            f.flush()

    t = threading.Thread(target=serve)
    t.start()
    assert record.brain('signals.list', since=0) == {'signals': []}
    t.join()
    server.close()
    shutil.rmtree(tmp_path)
    assert seen[0]['key'] == 'k-1'
