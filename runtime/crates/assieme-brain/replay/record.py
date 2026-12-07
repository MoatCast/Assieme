"""Record real inputs from this Mac for the replay harness.

    record.py snapshot OUT.tar          agent logs, state folder, ps, lsof and the core's answers, once
    record.py watch SECONDS OUT.jsonl   every 5 s: each terminal's status, its time and its screen, the agent processes,
                                        and the hook signals the brain received since the row before

Recordings stay on this Mac (default folder ~/.local/share/assieme-dev/replay), never in the repository.
BatchWise logs are never recorded: a folder or file path that names BatchWise is skipped, and a Codex log is skipped
when its first line does (that line is tested and discarded, never kept or printed).
"""
import collections
import datetime as dt
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import time

# runtime.rs MARKERS: variables of a surrounding agent session, which change how `claude` runs.
MARKERS = ('CLAUDECODE', 'CLAUDE_CODE_CHILD_SESSION', 'CLAUDE_CODE_ENTRYPOINT', 'CLAUDE_CODE_SESSION_ID',
           'CLAUDE_CODE_HOST_SESSION_ID', 'CLAUDE_CODE_SSE_PORT', 'CLAUDE_CODE_MESSAGING_SOCKET',
           'CLAUDE_CODE_MESSAGING_TOKEN', 'CLAUDE_CODE_SESSION_ATTENDED', 'CLAUDE_PID', 'CODEX_SANDBOX',
           'CODEX_SANDBOX_NETWORK_DISABLED', 'CODEX_THREAD_ID')

HOME = os.path.expanduser('~')
STATE = os.path.join(os.environ.get('XDG_STATE_HOME') or os.path.join(HOME, '.local/state'), 'assieme')
HOURS = 48      # logs newer than this
KEEP = 512_000  # a log over 4 MB keeps its first 64 KB and its last 512 KB (the readers only tail)
# Agent kind -> its program, as in launch.rs.
CLIS = (('claude', 'claude'), ('codex', 'codex'), ('gemini', 'gemini'), ('opencode', 'opencode'),
        ('cursor', 'cursor-agent'), ('antigravity', 'agy'))
AGENTS = rf'(^|/)({"|".join(p for _, p in CLIS)})(\s|$)'
BRAIN = r'\sbrain\s+--socket\s'  # the core starts the brain as `<core> brain --socket <dir>/brain.sock`


def core(method, sock='asm.sock', **params):
    path = os.path.join(STATE, sock)
    if sock == 'asm.sock' and os.environ.get('ASM_SOCKET'):
        path = os.environ['ASM_SOCKET']  # the core's socket as asm finds it: staged.py's own core
    req = {'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': params}
    if sock == 'brain.sock':
        try:  # the brain refuses calls that change or list state without the key it wrote at start
            with open(os.path.join(STATE, 'brain.key')) as k:
                req['key'] = k.read().strip()
        except OSError:
            pass
    s = socket.socket(socket.AF_UNIX)
    s.connect(path)
    with s, s.makefile('rwb') as f:
        f.write((json.dumps(req) + '\n').encode())
        f.flush()
        return json.loads(f.readline()).get('result')


def brain(method, **params):
    return core(method, **params, sock='brain.sock')


def codex_ok(path):
    with open(path, 'rb') as f:
        return b'batchwise' not in f.readline().lower()


def copy_logs(src, dst, ok):
    """Copy recent logs keeping their times; returns the number of files."""
    n, cutoff = 0, time.time() - HOURS * 3600
    for root, dirs, files in os.walk(src):
        dirs[:] = [d for d in dirs if 'batchwise' not in d.lower()]
        for name in files:
            p = os.path.join(root, name)
            if not name.endswith('.jsonl') or 'batchwise' in p.lower() or os.path.getmtime(p) < cutoff or not ok(p):
                continue
            q = os.path.join(dst, os.path.relpath(p, src))
            os.makedirs(os.path.dirname(q), exist_ok=True)
            size = os.path.getsize(p)
            with open(p, 'rb') as a, open(q, 'wb') as b:
                if size <= 4_000_000:
                    shutil.copyfileobj(a, b)
                else:
                    b.write(a.read(64_000))
                    a.seek(size - KEEP)
                    b.write(a.read())
            os.utime(q, (os.path.getatime(p), os.path.getmtime(p)))
            n += 1
    return n


def split_agents(ps):
    """From `ps -axo pid=,ppid=,command=`: (agent pid -> kind, the brain's own children among the agents)."""
    procs = {}
    for line in ps.splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3:
            procs[parts[0]] = (parts[1], parts[2])

    def of_the_brain(pid):
        seen = set()
        while pid in procs and pid not in seen:
            seen.add(pid)
            pid = procs[pid][0]
            if pid in procs and re.search(BRAIN, procs[pid][1]):
                return True
        return False

    kinds = {program: kind for kind, program in CLIS}
    agents, brain = {}, []
    for pid, (_, command) in procs.items():
        found = re.search(AGENTS, command)
        if not found:
            continue
        if of_the_brain(pid):  # its own one-off questions, not an agent
            brain.append(pid)
        else:
            agents[pid] = kinds[found.group(2)]
    return agents, brain


def agent_pids():
    ps = subprocess.run(['ps', '-axo', 'pid=,ppid=,command='], capture_output=True, text=True).stdout
    agents, brain = split_agents(ps)
    return ps, agents, len(brain)


def versions():
    """Kind -> the first line of `<program> --version`, None when missing, failing or too slow."""
    found = {}
    for kind, program in CLIS:
        try:
            r = subprocess.run([program, '--version'], capture_output=True, text=True, timeout=10, stdin=subprocess.DEVNULL)
            lines = r.stdout.strip().splitlines()
            found[kind] = lines[0] if r.returncode == 0 and lines else None
        except (OSError, subprocess.TimeoutExpired):
            found[kind] = None
    return found


def snapshot(out):
    with tempfile.TemporaryDirectory() as d:
        counts = {'claude': copy_logs(os.path.join(HOME, '.claude/projects'), f'{d}/claude', lambda p: True),
                  'codex': copy_logs(os.path.join(HOME, '.codex/sessions'), f'{d}/codex', codex_ok)}
        os.makedirs(f'{d}/state')
        for name in os.listdir(STATE):
            p = os.path.join(STATE, name)
            if os.path.isfile(p) and not name.endswith('.sock') and os.path.getsize(p) < 1_000_000:
                shutil.copy2(p, f'{d}/state/{name}')
            elif os.path.isdir(p) and name in ('teams', 'presets', 'briefs', 'drafts'):
                shutil.copytree(p, f'{d}/state/{name}')
        ps, pids, _ = agent_pids()
        open(f'{d}/ps.txt', 'w').write(ps)
        lsof = subprocess.run(['lsof', '-a', '-d', 'cwd', '-p', ','.join(pids), '-Fn'], capture_output=True, text=True).stdout if pids else ''
        open(f'{d}/lsof.txt', 'w').write(lsof)
        answers = {}  # method + params -> the core's result, replayed by the fake core
        try:
            answers[json.dumps(['machine.list', {}])] = core('machine.list')
            for all_ in (False, True):
                r = core('terminal.list', labels={}, all=all_)
                answers[json.dumps(['terminal.list', {'labels': {}, 'all': all_}])] = r
            for t in r['terminals']:
                a = t['address']
                answers[json.dumps(['terminal.get', {'terminal': a}])] = core('terminal.get', terminal=a)
                answers[json.dumps(['terminal.read', {'terminal': a, 'lines': 0}])] = core('terminal.read', terminal=a, lines=0)
        except OSError:
            pass  # no core running: the brains meet the same missing core
        json.dump(answers, open(f'{d}/core.json', 'w'))
        json.dump({'now': dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%S+00:00'), 'files': counts}, open(f'{d}/meta.json', 'w'))
        with tarfile.open(out, 'w') as t:  # tar keeps file times
            t.add(d, arcname='.')
    print(out, os.path.getsize(out) // 1024, 'KiB', counts)


def watch(seconds, out):
    end, since = time.time() + float(seconds), 0
    installed = versions()
    with open(out, 'a') as f:
        while time.time() < end:
            _, agents, brain_children = agent_pids()
            row = {'t': time.time(), 'agent_processes': len(agents),
                   'agent_kinds': dict(collections.Counter(agents.values())), 'brain_children': brain_children,
                   'versions': installed, 'terminals': []}
            try:
                for t in core('terminal.list', labels={}, all=False)['terminals']:
                    if t['state'] != 'finished':
                        row['terminals'].append({
                            'address': t['address'], 'kind': t['labels'].get('assieme.kind'), 'state': t['state'], 'cwd': t.get('cwd'),
                            'status': t.get('status'), 'status_ms': t.get('status_ms'),
                            'screen': core('terminal.read', terminal=t['address'], lines=60)['text']})
            except OSError:
                pass
            row['signals'] = []  # the hook signals that arrived since the row before
            try:
                r = brain('signals.list', since=since) or {}
                row['signals'], since = r.get('signals', []), r.get('next', since)
            except OSError:
                pass  # no brain running: the watch goes on
            f.write(json.dumps(row) + '\n')
            f.flush()
            time.sleep(5)


if __name__ == '__main__':
    os.umask(0o077)  # recordings hold terminal screens: the owner's only
    {'snapshot': lambda a: snapshot(a[0]), 'watch': lambda a: watch(*a)}[sys.argv[1]](sys.argv[2:])
