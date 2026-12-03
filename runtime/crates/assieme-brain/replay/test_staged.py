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
        kinds = staged.SCENARIOS[scenario][1]
        assert all(len(r['tasks'][k]) == staged.TASKS_PER_AGENT for r in mine for k in kinds)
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
    cut = start(workdir=str(tmp_path))['input'][:-3] + '"x'
    assert staged.answer(ask, codex, {'input': cut}) == ['esc']  # cut short, still read
    assert staged.answer(ask, codex, {'input': '{"cmd": "git co'}) == ['esc']  # cut before any folder: unknown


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


def test_setup_lists_the_folders_whose_claude_trust_the_owner_accepts(tmp_path, capsys):
    rows = staged.setup(2, root=str(tmp_path))
    listed = (tmp_path / 'claude-folders.txt').read_text().split()
    assert listed == [r['folder'] for r, k, _ in staged.pick(rows, None) if k == 'claude'] and listed
    assert str(tmp_path / 'claude-folders.txt') in capsys.readouterr().out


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
    assert len(chosen) == len(rows)
    others = [c for c in chosen if c[0]['model'] is None]
    assert 0.6 <= sum(c[2] for c in others) / len(others) <= 0.85
    one = staged.pick(rows, 1)
    assert [(r['scenario'], k) for r, k, _ in one] == [(s, kinds[0]) for s, (_, kinds) in staged.SCENARIOS.items()]
