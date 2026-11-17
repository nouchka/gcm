# Working on gcm-rust

## Build and test

Everything builds in the devcontainer (GTK4, libadwaita and VTE are installed there).

- `cargo build` — note that `cargo test` and `cargo clippy` do **not** rebuild `target/debug/gcm`.
- `cargo test` and `cargo clippy` must both pass before a commit.
- `make translations` after any change to `tools/make_po.py` or a user-visible text.
- `make deb` builds the Debian package in `build/`.

## Messages and translations

Every user-visible text goes through `tr()` / `tr_args()`. After adding or changing one:

1. `python3 tools/extract_messages.py po/gcm.pot`
2. add the text to the `TRANSLATIONS` table of `tools/make_po.py` (fr, de, it, ko, pl, pt_BR, ru)
3. `python3 tools/make_po.py`, then `make translations` in the devcontainer.

## Commits

- Commit as soon as a change is complete and tested; one commit per logical change
  (feature, fix, translations, docs), not one big commit at the end.
- Commit message: a short imperative summary line (no trailing period), then a body that
  explains why when it is not obvious.
- Keep commits **local**. Never push, open a merge request or tag without being asked.
- Commits made by an agent end with the attribution line given by the environment, e.g.
  `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.

## Version

The version lives in `Cargo.toml` (`version = "X.Y.Z-dev"`); `Cargo.lock` follows
(`cargo build` updates it) and `make deb` derives the Debian version from it.

**Increment it with every delivered change**, in the same commit as the change or in a
dedicated "Bump version to X.Y.Z-dev" commit right after it:

- new feature → minor (`2.0.0-dev` → `2.1.0-dev`)
- bug fix, translation or documentation only → patch (`2.1.0-dev` → `2.1.1-dev`)
- breaking change of `gcm.conf` compatibility → major

Several changes delivered together share a single increment.

## CI and releases

`.gitlab-ci.yml` runs clippy and `make check` on merge requests, `master` and tags.

- `master` also builds a development package, `gcm_<X.Y.Z>~dev<pipeline>_amd64.deb`
  (job artifact, kept 30 days).
- A tag `vX.Y.Z` builds the release package `gcm_<X.Y.Z>_amd64.deb`; the tag is the version
  (the job rewrites `Cargo.toml` itself). Release with `git tag vX.Y.Z && git push origin vX.Y.Z`,
  after bumping `Cargo.toml` to the same number for the next `-dev` cycle.
- The tag pipeline also creates a GitLab release; its notes are the titles of the commits since
  the previous tag, so write meaningful commit titles.
- Locally, `make deb DEB_VERSION=<version>` overrides the package version.

The release procedure is written down in `.prompts/release.md` (tag with the changelog of the commit
titles, then bump to the next `-dev`).
