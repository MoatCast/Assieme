# Contributing

Assieme is a project for the community, and code, bug reports and ideas are all welcome. It is a work in progress and
changes quickly.

**Feedback is welcome.** Please [open a feedback issue](https://github.com/MoatCast/assieme/issues/new?template=feedback.yml)
and say what works well for you and what does not.

**To ask for a feature,** [fill in the feature request form](https://github.com/MoatCast/assieme/issues/new?template=feature_request.yml),
or add a 👍 to a request that is already there.

**Questions go in [Q&A](https://github.com/MoatCast/assieme/discussions/categories/q-a)** in Discussions.

**Bug reports are welcome.** Please [fill in the bug report form](https://github.com/MoatCast/assieme/issues/new?template=bug_report.yml),
or click Report a problem in Settings › General. It asks what you did, what you expected, what happened, and which
versions of Assieme, macOS, Claude Code and Codex you use. Remove anything private from logs and screenshots first.

**Code contributions are more than welcome.** Fork the repository and open a pull request against `main`.

- For a small fix, open the pull request directly. For a new feature or a large change,
  [ask for it](https://github.com/MoatCast/assieme/issues/new?template=feature_request.yml) first, so we can agree on the
  approach before you spend time on it.
- Keep each pull request to one change, and say what it does and how you tested it.
- The [README](README.md#get-started) explains how to build from source. No tests run automatically on a pull request,
  so please run the ones for the part you changed:
  - the runtime and the brain: `just check` in `runtime/` (also needs `cargo-nextest` and `cargo-deny`)
  - the app: `npm test` and `npm run build` in `app/`
- For interface changes, take colours, fonts and sizes from `app/src/tokens.css`, as
  [design-tokens.md](app/src/design-tokens.md) describes, and include a screenshot.

Contributions are covered by the project's [Apache-2.0 licence](LICENSE).

Security problems have their own route: see [SECURITY.md](SECURITY.md).
