"""The stuck model: session groups, the volume gate, cross-fitted logistic regression and weights export.

    stuck.py groups STRETCHES [--test-public PATH] [--state DIR] [--points POINTS]
    stuck.py train STRETCHES [--groups PATH] [--state DIR]
    stuck.py broad POINTS STRETCHES [--groups PATH] [--test-public PATH] [--state DIR] [--splits 20]

Prints counts, rates and intervals only. Exits 3 when no agent kind passes the volume gate.
The model needs numpy and scikit-learn (imported only when training).
"""
import argparse
import datetime
import hashlib
import json
import os
import sys

_STATE_HOME = os.environ.get('XDG_STATE_HOME') or os.path.expanduser('~/.local/state')  # as quiet::state_dir
STATE = os.path.join(_STATE_HOME, 'assieme/ladder/stuck')
TEST_PUBLIC = os.path.join(_STATE_HOME, 'assieme/ladder/testset/test-public.jsonl')
SALT = 'assieme-stuck-groups-1'
NAMES = ['repeat_same', 'repeat_error', 'alternating', 'cusum_failures', 'alarm_ratio', 'steps_in_turn',
         'secs_in_turn', 'steps_since_new_edit', 'secs_since_new_edit', 'secs_since_pass', 'fails_last10',
         'distinct_inputs_last10', 'same_input_run', 'tokens_per_step_last10', 'codex', 'unproductive_tail', 'edits_last10',
         'failing_repeats_last10']


def _h(session):
    return int(hashlib.sha256((SALT + session).encode()).hexdigest(), 16)


def groups(rows, test_public_sessions, k=5):
    """session -> "0".."k-1" or "final". Staged rows are ignored (ruling R4)."""
    rows = [r for r in rows if not r['staged']]
    out = {r['session']: 'final' for r in rows if r['session'] in test_public_sessions}
    stuck = {}  # kind -> sessions with a stuck stretch
    for r in rows:
        if r['label'] == 'stuck' and r['session'] not in out:
            stuck.setdefault(r['kind'], set()).add(r['session'])
    for sessions in stuck.values():
        for i, s in enumerate(sorted(sessions, key=lambda s: (_h(s), s))):
            out[s] = str(i % k)
    for r in rows:
        out.setdefault(r['session'], str(_h(r['session']) % k))
    return out


def gate(rows, groups, min_sessions=30):
    """Per kind, over cross-fitted sessions only (groups 0..k-1, not final, not staged)."""
    out = {}
    seen = {}
    for r in rows:
        if r['staged'] or groups.get(r['session'], 'final') == 'final':
            continue
        g = out.setdefault(r['kind'], {'stuck_sessions': 0, 'false_alarm_sessions': 0, 'stretches': 0, 'unscored': 0})
        g['stretches'] += 1
        g['unscored'] += r['label'] is None
        key = (r['kind'], r['session'], r['label'])
        if r['label'] in ('stuck', 'false alarm') and key not in seen:
            seen[key] = 1
            g['stuck_sessions' if r['label'] == 'stuck' else 'false_alarm_sessions'] += 1
    for g in out.values():
        g['passes'] = g['stuck_sessions'] >= min_sessions and g['false_alarm_sessions'] >= min_sessions
    return out


def read_rows(path):
    with open(path) as f:
        return [json.loads(line) for line in f if line.strip()]


def test_public_sessions(path):
    """Only the `session` of each line; the file is large, so one line at a time."""
    found = set()
    with open(path) as f:
        for line in f:
            found.add(json.loads(line)['session'])
    return found


def write_private(state, name, data, lines=False):
    os.makedirs(state, mode=0o700, exist_ok=True)
    os.chmod(state, 0o700)
    path = os.path.join(state, name)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, 'w') as f:
        if lines:
            f.writelines(json.dumps(d) + '\n' for d in data)
        else:
            json.dump(data, f)
    os.chmod(path, 0o600)


def usable(rows):
    """Labelled, live rows: the only ones ever trained or scored."""
    return [r for r in rows if not r['staged'] and r['label'] in ('stuck', 'false alarm')]


def matrix(rows, names=NAMES):
    import numpy as np
    return np.array([[r['features'][n] for n in names] for r in rows], dtype=float)


def labels(rows):
    import numpy as np
    return np.array([r['label'] == 'stuck' for r in rows], dtype=int)


def log1p_clipped(x):
    """ln(1 + max(x, 0)), a non-finite value taken as 0: the same transform as certify.rs."""
    import numpy as np
    return np.log1p(np.clip(np.nan_to_num(x, nan=0, posinf=0, neginf=0), 0, None))


def pipeline():
    from sklearn.linear_model import LogisticRegression
    from sklearn.pipeline import make_pipeline
    from sklearn.preprocessing import FunctionTransformer, StandardScaler
    return make_pipeline(FunctionTransformer(log1p_clipped), StandardScaler(),
                         LogisticRegression(C=1, class_weight='balanced', max_iter=1000))


def fit(rows, names=NAMES, positive='stuck', negatives=('false alarm',), weights=None, model=None):
    """Live rows labelled `positive` (1) or one of `negatives` (0); `weights` align with `rows`; `model` is a
    Pipeline (default `pipeline()`). The defaults are today's model."""
    import numpy as np
    keep = [i for i, r in enumerate(rows) if not r['staged'] and r['label'] in (positive, *negatives)]
    rows = [rows[i] for i in keep]
    y = np.array([r['label'] == positive for r in rows], dtype=int)
    if len(set(y)) < 2:
        raise ValueError(f'cannot train: {len(rows)} labelled rows hold only one class')
    model = model or pipeline()
    if weights is None:
        return model.fit(matrix(rows, names), y)
    return model.fit(matrix(rows, names), y, **{f'{model.steps[-1][0]}__sample_weight': np.asarray(weights, dtype=float)[keep]})


def _fit_old(rows):
    """The pre-broad `fit`, kept only so a test proves the defaults of `fit` still give today's model."""
    rows = usable(rows)
    return pipeline().fit(matrix(rows), labels(rows))


def crossfit(rows, groups):
    """Out-of-fold rows for groups 0..4 (model trained on the other four) and `final` (shipped model)."""
    rows = [r for r in usable(rows) if r['session'] in groups]
    out = []
    for name in sorted(set(groups.values())):
        test = [r for r in rows if groups[r['session']] == name]
        train = [r for r in rows if groups[r['session']] not in (name, 'final')]
        if not test:
            continue
        p = fit(train).predict_proba(matrix(test))[:, 1]
        out += [{'session': r['session'], 'kind': r['kind'], 'at': r['at'], 'hours': r['hours'],
                 'label': r['label'], 'group': name, 'p': float(q)} for r, q in zip(test, p)]
    return out


def export(pipe, folder, train, parity_rows, today=None):
    sc, lr = pipe.named_steps['standardscaler'], pipe.named_steps['logisticregression']
    write_private(folder, 'weights.json', {
        'names': NAMES, 'transform': 'log1p', 'mean': sc.mean_.tolist(), 'scale': sc.scale_.tolist(), 'coef': lr.coef_[0].tolist(),
        'intercept': float(lr.intercept_[0]), 'C': lr.C, 'trained': today or datetime.date.today().isoformat(),
        'rows': len(train), 'sessions': len({r['session'] for r in train})})
    x = matrix(parity_rows)
    write_private(folder, 'parity.json', {'features': x.tolist(), 'p': pipe.predict_proba(x)[:, 1].tolist()})


def parity_sample(rows, n=50):
    return sorted(usable(rows), key=lambda r: (_h(r['session'] + str(r['at'])), r['session'], r['at']))[:n]


def _auroc(y, s):
    from sklearn.metrics import roc_auc_score
    return float(roc_auc_score(y, s)) if len(set(y)) == 2 else None


def _recall(y, s):
    """Flag the top-q share by score, q = stuck share; stuck recall. Rows tied at the cut are credited
    fractionally (expected recall under random tie-breaking), so row order never matters."""
    import numpy as np
    k = int(y.sum())
    if not k:
        return None
    cut = np.sort(s)[::-1][k - 1]
    above, tied = s > cut, s == cut
    return float((y[above].sum() + y[tied].sum() * (k - above.sum()) / tied.sum()) / k)


def _interval(rows_by_session, stat, draws=1000, seed=0, level=0.95):
    """By-session bootstrap interval (default 95%) of stat(y, model score, alarm_ratio score); None draws are dropped."""
    import numpy as np
    rng = np.random.default_rng(seed)
    keys = sorted(rows_by_session)
    vals = []
    for _ in range(draws):
        pick = [rows_by_session[keys[i]] for i in rng.integers(0, len(keys), len(keys))]
        v = stat(*[np.concatenate([b[j] for b in pick]) for j in range(3)])
        if v is not None:
            vals.append(v)
    return (float(np.percentile(vals, 50 * (1 - level))), float(np.percentile(vals, 100 - 50 * (1 - level)))) if vals else None


def report(oof, rows):
    """Printable lines per kind over out-of-fold rows (groups 0..4): counts, rates, intervals only."""
    import numpy as np
    ratio = {(r['session'], r['kind'], r['at']): r['features']['alarm_ratio'] for r in rows}
    fmt = lambda v: 'null' if v is None else f'{v:.3f}'
    ci = lambda i: 'null' if i is None else f'[{i[0]:.3f}, {i[1]:.3f}]'
    lines = []
    for kind in sorted({r['kind'] for r in oof}):
        mine = [r for r in oof if r['kind'] == kind and r['group'] != 'final']
        if not mine:
            continue
        y = np.array([r['label'] == 'stuck' for r in mine], dtype=int)
        s = np.array([r['p'] for r in mine])
        a = np.array([ratio[(r['session'], r['kind'], r['at'])] for r in mine])
        by = {}
        for i, r in enumerate(mine):
            by.setdefault(r['session'], []).append(i)
        by = {k: (y[v], s[v], a[v]) for k, v in by.items()}
        lines.append(f"{kind}: {len(mine)} stretches, {len(by)} sessions, stuck share {y.mean():.3f}")
        stats = [('AUROC model', lambda y, s, a: _auroc(y, s)), ('AUROC alarm_ratio', lambda y, s, a: _auroc(y, a)),
                 ('recall at alarm share, model', lambda y, s, a: _recall(y, s)),
                 ('recall at alarm share, alarm_ratio', lambda y, s, a: _recall(y, a))]
        for name, f in stats:
            lines.append(f"  {name}: {fmt(f(y, s, a))} 95% {ci(_interval(by, f))}")
        lines.append('  step 2 alone (every alarm acted on): share 1.000, recall 1.000')
    return lines


def compare(old, new, rows):
    """Paired by-session bootstrap (2000 draws, seed 7, 90%) of new AUROC minus old AUROC over non-final rows
    present in both files; tail_auroc scores the unfitted unproductive_tail on the same rows."""
    import numpy as np
    key = lambda r: (r['session'], round(r['at'] * 1e6))
    fail = lambda msg: print(msg, file=sys.stderr) or 1
    old_live = [r for r in old if r['group'] != 'final']
    new_live = [r for r in new if r['group'] != 'final']
    for name, rs in [('the old file', old_live), ('the new file', new_live), ('the stretches file', rows)]:
        if len({key(r) for r in rs}) < len(rs):
            return fail(f'duplicate rows for one session and time in {name}')
    old = {key(r): r for r in old_live}
    tail = {key(r): r['features']['unproductive_tail'] for r in rows}
    joined = [(old[key(r)], r) for r in new_live if key(r) in old and key(r) in tail]
    if not joined:
        return fail('no rows joined')
    if any(o['label'] != n['label'] for o, n in joined):
        return fail('old and new label the same row differently; they are not from the same snapshot')
    by = {}
    for o, n in joined:
        by.setdefault(n['session'], []).append((n['label'] == 'stuck', n['p'], o['p'], tail[key(n)]))
    by = {k: tuple(np.array(c, dtype=float) for c in zip(*v)) for k, v in by.items()}
    y, new_s, old_s, tail_s = (np.concatenate([b[j] for b in by.values()]) for j in range(4))
    if len(set(y)) < 2:
        return fail('the joined rows hold one class')
    draws = []
    def diff(y, n, o):
        a, b = _auroc(y, n), _auroc(y, o)
        if a is not None and b is not None:
            draws.append(1)
            return a - b
    d = diff(y, new_s, old_s)
    draws.clear()
    lo, hi = _interval({k: v[:3] for k, v in by.items()}, diff, draws=2000, seed=7, level=0.90)
    print(json.dumps({'rows': len(y), 'old_auroc': _auroc(y, old_s), 'new_auroc': _auroc(y, new_s),
                      'difference': d, 'lower_90': lo, 'upper_90': hi, 'tail_auroc': _auroc(y, tail_s),
                      'old_rows': len(old_live), 'new_rows': len(new_live),
                      'dropped_no_old': sum(key(r) not in old for r in new_live),
                      'dropped_no_stretch': sum(key(r) not in tail for r in new_live if key(r) in old),
                      'draws_used': len(draws)}))
    return 0


BROAD_NAMES = [n for n in NAMES if n not in ('repeat_same', 'repeat_error', 'alternating', 'cusum_failures', 'alarm_ratio')]
FOLDS = ['0', '1', '2', '3', '4']


def group_of(session, groups, final_sessions):
    """A test-public session is always final; one in neither file gets its hash group."""
    if session in final_sessions:
        return 'final'
    return groups.get(session) or str(_h(session) % 5)


def resumed_components(points):
    """session -> root for sessions sharing a turn point (same kind, time and features) with another session: a
    resumed copy of a log. Members are joined transitively; the root is the member with the lowest _h."""
    parent = {}

    def find(x):
        while parent.get(x, x) != x:
            x = parent[x]
        return x
    first = {}
    for p in points:
        s = first.setdefault((p['kind'], p['at'], tuple(p['features'][n] for n in NAMES)), p['session'])
        a, b = find(s), find(p['session'])
        if a != b:
            parent[max(a, b, key=_h)] = min(a, b, key=_h)
    return {s: find(s) for s in set(parent) | set(parent.values())}


def merged_groups(groups, points, final_sessions):
    """A copy of groups where every member of a resumed component has one group: final if any member is final,
    else the root's group. Sessions in no component keep their entry."""
    out = dict(groups)
    members = {}
    for s, root in resumed_components(points).items():
        members.setdefault(root, []).append(s)
    for root, ms in members.items():
        final = any(group_of(m, groups, final_sessions) == 'final' for m in ms)
        want = 'final' if final else group_of(root, groups, final_sessions)
        out.update({m: want for m in ms})
    return out


def broad_usable(points):
    return [p for p in points if not p['staged'] and p['label'] in ('stuck', 'progress')]


def _gbm():
    from sklearn.ensemble import HistGradientBoostingClassifier
    from sklearn.pipeline import make_pipeline
    return make_pipeline(HistGradientBoostingClassifier(random_state=0))


def _oof_rows(test, model, names, g):
    p = model.predict_proba(matrix(test, names))[:, 1]
    return [{'session': r['session'], 'kind': r['kind'], 'at': r['at'], 'hours': r['hours'],
             'label': r['label'], 'group': g, 'p': float(q)} for r, q in zip(test, p)]


def broad_crossfit(points, stretches, groups, final_sessions, recipe):
    """Out-of-fold scores of the usable alarm stretches of groups 0..4, each from a model that saw no point or
    stretch of its group nor any final session."""
    of = lambda r: group_of(r['session'], groups, final_sessions)
    pts = broad_usable(points)
    alarms = usable(stretches)
    test_rows = [r for r in alarms if r['session'] in groups and of(r) in FOLDS]
    out = []
    for g in FOLDS:
        test = [r for r in test_rows if of(r) == g]
        if not test:
            continue
        train = [r for r in pts if of(r) not in (g, 'final')]
        kw = {'names': BROAD_NAMES, 'negatives': ('progress', 'false alarm')}
        if recipe == 'pooled':
            extra = [r for r in alarms if of(r) not in (g, 'final')]
            if not extra:
                raise ValueError(f'cannot pool: no alarm stretch trains fold {g}')
            # each alarm row weighs len(train)/len(extra): all alarm rows together weigh as much as all points
            kw['weights'] = [1.0] * len(train) + [len(train) / len(extra)] * len(extra)
            train = train + extra
        elif recipe == 'broad-gbm':
            kw['model'] = _gbm()
        elif recipe != 'broad':
            raise ValueError(f'unknown recipe {recipe}')
        out += _oof_rows(test, fit(train, **kw), BROAD_NAMES, g)
    return out


def _by_kind_auroc(rows):
    import numpy as np
    out = {}
    for kind in sorted({r['kind'] for r in rows}):
        mine = [r for r in rows if r['kind'] == kind]
        out[kind] = _auroc(np.array([r['label'] == 'stuck' for r in mine], dtype=int), np.array([r['p'] for r in mine]))
    return out


def repeated(points, stretches, final_sessions, splits=20, groups=None):
    """Per split r, sessions (not final in the merged groups) fall in groups _h(f"{r}:{root}") % 5, root being the
    session's resumed-component root (itself if none); today's model (alarm stretches, 18 names) and "broad" (points,
    BROAD_NAMES) score every usable non-final alarm stretch out of fold."""
    import numpy as np
    grp = merged_groups(groups or {}, points, final_sessions)
    root = resumed_components(points)
    keep = lambda x: group_of(x['session'], grp, final_sessions) != 'final'
    alarms = [r for r in usable(stretches) if keep(r)]
    pts = [p for p in broad_usable(points) if keep(p)]
    sessions = {x['session'] for x in alarms + pts}
    got = {'baseline': {}, 'broad': {}}
    for r in range(splits):
        split = {s: str(_h(f"{r}:{root.get(s, s)}") % 5) for s in sessions}
        of = lambda x: split[x['session']]
        oof = {'baseline': [], 'broad': []}
        for g in FOLDS:
            test = [x for x in alarms if of(x) == g]
            if not test:
                continue
            oof['baseline'] += _oof_rows(test, fit([x for x in alarms if of(x) != g]), NAMES, g)
            oof['broad'] += _oof_rows(test, fit([x for x in pts if of(x) != g], names=BROAD_NAMES,
                                                negatives=('progress', 'false alarm')), BROAD_NAMES, g)
        for recipe, rows in oof.items():
            for kind, a in _by_kind_auroc(rows).items():
                got[recipe].setdefault(kind, []).append(a)
    out = {'splits': splits, 'difference': {}}
    for recipe, kinds in got.items():
        out[recipe] = {k: {'mean': float(np.mean([a for a in v if a is not None])) if any(a is not None for a in v) else None,
                           'min': min((a for a in v if a is not None), default=None),
                           'max': max((a for a in v if a is not None), default=None)} for k, v in kinds.items()}
    for kind in got['broad']:
        d = [b - a for a, b in zip(got['baseline'].get(kind, []), got['broad'][kind]) if a is not None and b is not None]
        out['difference'][kind] = float(np.mean(d)) if d else None
    return out


def validity(points, groups, final_sessions):
    """Grouped out-of-fold on the points: AUROC of stuck against progress; and of a model trained on timeout and
    progress points only, scoring interrupted against progress points."""
    import numpy as np
    of = lambda x: group_of(x['session'], groups, final_sessions)
    pts = [p for p in broad_usable(points) if of(p) != 'final']
    kw = {'names': BROAD_NAMES, 'negatives': ('progress',)}
    ys, ss, yi, si = [], [], [], []
    for g in FOLDS:
        test = [p for p in pts if of(p) == g]
        train = [p for p in pts if of(p) != g]
        if not test:
            continue
        x = matrix(test, BROAD_NAMES)
        ys += [p['label'] == 'stuck' for p in test]
        ss += list(fit(train, **kw).predict_proba(x)[:, 1])
        keep = [i for i, p in enumerate(test) if p['how'] in ('interrupted', 'progress')]
        model = fit([p for p in train if p['how'] in ('timeout', 'progress')], **kw)
        yi += [test[i]['how'] == 'interrupted' for i in keep]
        si += list(model.predict_proba(x[keep])[:, 1]) if keep else []
    return {'points': len(ys), 'auroc': _auroc(np.array(ys, dtype=int), np.array(ss)),
            'interrupted_points': int(sum(yi)), 'interrupted_vs_progress_auroc': _auroc(np.array(yi, dtype=int), np.array(si))}


def _recipe_summary(oof):
    """Per kind: rows, sessions, out-of-fold AUROC and its 90% by-session interval."""
    import numpy as np
    out = {}
    for kind in sorted({r['kind'] for r in oof}):
        mine = [r for r in oof if r['kind'] == kind]
        y = np.array([r['label'] == 'stuck' for r in mine], dtype=int)
        s = np.array([r['p'] for r in mine])
        by = {}
        for i, r in enumerate(mine):
            by.setdefault(r['session'], []).append(i)
        by = {k: (y[v], s[v], s[v]) for k, v in by.items()}
        ci = _interval(by, lambda y, s, a: _auroc(y, s), level=0.90)
        out[kind] = {'rows': len(mine), 'sessions': len(by), 'auroc': _auroc(y, s),
                     'lower_90': ci and ci[0], 'upper_90': ci and ci[1]}
    return out


def broad(a):
    points, stretches = read_rows(a.points), read_rows(a.stretches)
    final = test_public_sessions(a.test_public)
    grp = merged_groups(json.load(open(a.groups or os.path.join(a.state, 'groups.json')))['groups'], points, final)
    counts = {}
    for field in ('label', 'how', 'end', 'kind'):
        c = {}
        for p in points:
            k = 'staged' if p['staged'] else str(p[field])
            c[k] = c.get(k, 0) + 1
        counts[field] = dict(sorted(c.items()))
    summary = {'counts': counts, 'validity': validity(points, grp, final), 'recipes': {}}
    for recipe in ('broad', 'pooled', 'broad-gbm'):
        oof = broad_crossfit(points, stretches, grp, final, recipe)
        write_private(a.state, f'oof-{recipe}.jsonl', oof, lines=True)
        summary['recipes'][recipe] = _recipe_summary(oof)
    summary['repeated'] = repeated(points, stretches, final, a.splits, grp)
    write_private(a.state, 'broad.json', summary)
    print(json.dumps(summary))
    return 0


def train(rows, a):
    info = json.load(open(a.groups or os.path.join(a.state, 'groups.json')))
    grp = info['groups']
    if not any(c['passes'] for c in info['gate'].values()):
        print('no agent kind passes the volume gate')
        return 3
    try:
        oof = crossfit(rows, grp)
    except ValueError as e:
        print(e)
        return 2
    write_private(a.state, 'oof.jsonl', oof, lines=True)
    train_rows = [r for r in usable(rows) if grp.get(r['session'], 'final') != 'final' and r['session'] in grp]
    try:
        shipped = fit(train_rows)
    except ValueError as e:
        print(e)
        return 2
    export(shipped, a.state, train_rows, parity_sample(rows))
    print(f"shipped model: C 1, {len(train_rows)} rows, {len({r['session'] for r in train_rows})} sessions")
    print('\n'.join(report(oof, rows)))
    print('thresholds from the 5 cross-fitted models are applied to the shipped one: the guarantee is approximate')
    return 0


def main(argv):
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest='cmd', required=True)
    g = sub.add_parser('groups')
    g.add_argument('stretches')
    g.add_argument('--test-public', default=TEST_PUBLIC)
    g.add_argument('--state', default=STATE)
    g.add_argument('--points')
    t = sub.add_parser('train')
    t.add_argument('stretches')
    t.add_argument('--groups')
    t.add_argument('--state', default=STATE)
    b = sub.add_parser('broad')
    b.add_argument('points')
    b.add_argument('stretches')
    b.add_argument('--groups')
    b.add_argument('--test-public', default=TEST_PUBLIC)
    b.add_argument('--state', default=STATE)
    b.add_argument('--splits', type=int, default=20)
    c = sub.add_parser('compare')
    c.add_argument('old_oof')
    c.add_argument('new_oof')
    c.add_argument('--stretches', required=True)
    a = p.parse_args(argv)
    if a.cmd == 'broad':
        return broad(a)
    rows = read_rows(a.stretches)
    if a.cmd == 'compare':
        return compare(read_rows(a.old_oof), read_rows(a.new_oof), rows)
    if a.cmd == 'train':
        return train(rows, a)
    final = test_public_sessions(a.test_public)
    grp = groups(rows, final)
    if a.points:  # resumed copies share a group, so reader.py folds gets merged groups too
        grp = merged_groups(grp, read_rows(a.points), final)
    gt = gate(rows, grp)
    write_private(a.state, 'groups.json', {'groups': grp, 'gate': gt})
    live = [r for r in rows if not r['staged']]
    for kind, c in sorted(gt.items()):
        print(f"{kind}: stuck sessions {c['stuck_sessions']}, false-alarm sessions {c['false_alarm_sessions']}, "
              f"stretches {c['stretches']}, unscored {c['unscored']}, passes {c['passes']}")
    for name in ['0', '1', '2', '3', '4', 'final']:
        mine = [r for r in live if grp[r['session']] == name]
        cells = {}
        for r in mine:
            cells[(r['kind'], r['label'] or 'unscored')] = cells.get((r['kind'], r['label'] or 'unscored'), 0) + 1
        print(f"group {name}: {len({r['session'] for r in mine})} sessions, {len(mine)} stretches, "
              + ', '.join(f'{k} {l} {n}' for (k, l), n in sorted(cells.items())))
    return 0 if any(c['passes'] for c in gt.values()) else 3


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
