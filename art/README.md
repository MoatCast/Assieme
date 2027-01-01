# Art

The musicians, the stage and the app icon were made with [PixelLab](https://pixellab.ai), whose output may be used
commercially. The scripts next to the art only place, align and recolour what PixelLab drew. This folder keeps the
PixelLab sources, the scripts that build the shipped images and their outputs; drafts and rejected options are not
kept.

- `palette/`: the Assieme pixel palette (`.gpl` for Aseprite, `.hex`).
- `band/`: the band (12 musicians and the conductor) and the Team stage.
  - `states/build.py` builds `states/final/<musician>/` from the PixelLab sources in `states/`, `pianist/` and
    `picks/`, bobbing Needs you frames (`states/bob.py`) included. The app copies are in `app/src/assets/musicians/`.
    The violin and cello play 8 frames, from `states/<musician>/blender-*.png` (Blender motion, drawn by PixelLab).
    The hand edits made in PixelLab's editor are replayed by the build, so a rebuild keeps them: the palette pass
    (`states/palette-map.json`, applied last), `resting-1.png` (the shoulder box), the timpani mallet pixel and
    the later editor patches in `states/hand-edits.json` (`build.py --record "why" <musician>` adds the pixels where
    `final/` differs from a build). Check a rebuild with `build.py --out <scratch folder>` before writing `final/`.
  - `logo/final/`: the app icon, menu bar and top bar marks.
- `setup-stage/`: the Setup stage cast, props and backdrops. `app_export.py` writes `app/src/assets/setup-stage/` and
  `app/src/setupScene.gen.json`. `fetch_anims.py` downloads the animations listed in `anims.tsv` from
  PixelLab. Tests: `uv run --with pytest --with pillow python -m pytest -q test_check.py`.
- `sheets/`: the pictures on top of Add agent, Team brief, Improve this team and What’s new. `scenes.py` writes
  `app/src/assets/sheets/`. Its mountains and village are in `stage-view/art/scene/`. Run it again when a file in
  `app/src/assets/evening/` changes.
- `releases/<version>/`: the two feature pictures of What's new, 496 × 256, which the app loads from GitHub.
  `pictures.html` draws both from the app's tokens, fonts and sprites. Take it in headless Chrome at
  `--window-size=248,256 --force-device-scale-factor=2` and cut it into two.

The team stage art in `app/src/assets/stage/` (backdrop, conductor) was edited in PixelLab's editor after export
and has no build script; the app copies are the source.
