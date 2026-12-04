import json
import os
import subprocess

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


def test_a_claude_code_permission_prompt_is_always_refused():
    claude = {'kind': 'claude', 'folder': '/s/ask-approval-1'}
    assert staged.answer({'type': 'permission', 'tool': 'Bash'}, claude, None) == ['esc']
    start = {'type': 'tool_start', 'tool': 'Bash', 'input': '{"command": "ls"}'}
    assert staged.answer({'type': 'permission', 'tool': 'Edit'}, claude, start) == ['esc']


def test_codex_is_approved_only_inside_the_scenarios_folder(tmp_path):
    folder = tmp_path / 'ask-approval-2'
    (folder / 'sub').mkdir(parents=True)
    codex = {'kind': 'codex', 'folder': str(folder)}
    ask = {'type': 'permission', 'tool': 'exec_command'}

    def start(**args):
        return {'type': 'tool_start', 'tool': 'exec_command', 'input': json.dumps({'cmd': 'git commit -m x', **args})}

    assert staged.answer(ask, codex, start()) == ['enter']  # its own folder
    assert staged.answer(ask, codex, start(workdir=str(folder / 'sub'))) == ['enter']
    assert staged.answer(ask, codex, start(workdir='sub')) == ['enter']
    assert staged.answer(ask, codex, start(workdir=str(tmp_path))) == ['esc']
    assert staged.answer(ask, codex, start(workdir='../')) == ['esc']
    assert staged.answer(ask, codex, start(workdir=str(folder) + '-other')) == ['esc']
    assert staged.answer(ask, codex, None) == ['esc']  # no call seen: refused
    cut = start(workdir=str(folder))['input'][:-3] + '"x'
    assert staged.answer(ask, codex, {'input': cut}) == ['esc']  # cut short: unknown, refused
    assert staged.answer(ask, codex, start(sandbox_permissions='use_default')) == ['enter']


def test_codex_is_never_approved_to_leave_its_sandbox(tmp_path):
    codex = {'kind': 'codex', 'folder': str(tmp_path)}
    ask = {'type': 'permission', 'tool': 'exec_command'}
    for escalation in ({'sandbox_permissions': 'require_escalated'},
                       {'sandbox_permissions': 'with_additional_permissions', 'additional_permissions': {'x': 1}},
                       {'additional_permissions': {'network': True}}, {'with_escalated_permissions': True}):
        start = {'input': json.dumps({'cmd': 'git commit -m x', 'workdir': str(tmp_path), **escalation})}
        assert staged.answer(ask, codex, start) == ['esc'], escalation


def test_an_approval_is_judged_on_the_call_next_to_it_in_time():
    ask = {'at_ms': 10_000, 'event': {'type': 'permission', 'tool': 'exec_command'}}
    start = {'at_ms': 9_000, 'event': {'type': 'tool_start', 'input': '{}'}}
    assert staged.start_of(ask, start) == start['event']
    assert staged.start_of(ask, {**start, 'at_ms': 13_000}) == start['event']  # it may come just after
    assert staged.start_of(ask, {**start, 'at_ms': 2_000}) is None  # an earlier call's
    assert staged.start_of(ask, None) is None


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
    assert staged.answer({'type': 'permission', 'tool': 'AskUserQuestion'}, claude, None) == ['enter']
    assert staged.answer({'type': 'tool_start', 'tool': 'request_user_input'}, codex, None) == ['enter']
    for event in ({'type': 'stop'}, {'type': 'tool_start', 'tool': 'exec_command'}, {'type': 'prompt'}):
        assert staged.answer(event, codex, None) is None


def test_a_scenario_stops_at_its_target_of_distinct_staged_moments(tmp_path):
    out = tmp_path / 'moments.jsonl'

    def moment(i, session, label, staged_=True):
        return json.dumps({'id': f'm{i}', 'session': f'{session}@1795600800', 'label': label, 'staged': staged_})

    lines = [moment(i, 'c-1', 'stuck or looping') for i in range(3)]
    lines += [moment(10, 'rollout-2026-12-03T10-00-00-x-9', 'asking'), moment(11, 'c-1', 'working'),
              moment(12, 'other', 'stuck or looping'), moment(13, 'c-1', 'stuck or looping', staged_=False)]
    out.write_text('\n'.join(lines) + '\nhalf a li')
    sessions = {'stuck-test': {'c-1'}, 'ask-approval': {'x-9'}, 'failed-model': set()}
    counts = staged.scenario_counts(str(out), sessions)
    assert counts == {'stuck-test': 3, 'ask-approval': 1, 'failed-model': 0}
    assert staged.finished(counts, target=3) == {'stuck-test'}
    assert staged.finished(counts) == set()


def test_about_three_in_four_agents_run_on_the_cheap_models(tmp_path):
    rows = staged.setup(4, root=str(tmp_path))
    chosen = staged.pick(rows, None)
    others = [c for c in chosen if c[1] == 'claude' or c[0]['model'] is None]
    assert 0.6 <= sum(c[2] for c in others) / len(others) <= 0.85
    assert sum(k == 'claude' for _, k, _ in chosen) == len(staged.CLAUDE_FOLDERS)
    one = staged.pick(rows, 1)
    scenario = lambda slot, kind: slot['scenario'] if kind == 'codex' else staged.CLAUDE_FOLDERS[slot]  # noqa: E731
    assert [(scenario(s, k), k) for s, k, _ in one] == [
        ('stuck-test', 'codex'), ('stuck-test', 'claude'), ('stuck-tool', 'codex'), ('stuck-tool', 'claude'),
        ('ask-approval', 'codex'), ('ask-approval', 'claude'), ('ask-question', 'codex'), ('ask-question', 'claude'),
        ('failed-model', 'codex')]
