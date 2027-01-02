# Releasing

Releases are fully automated by `.github/workflows/release.yml` on every push to `main`.
Versioning is driven by **Conventional Commits** — the pipeline computes the bump from
commit messages since the last `v*` tag (`scripts/compute_version.sh`).

## Commit message convention

```
<type>[optional scope][!]: <subject>
```

| Commit | Bump |
| --- | --- |
| `fix: ...` / `perf: ...` | patch |
| `feat: ...` | minor |
| any type with `!` (e.g. `refactor!: ...`) or a `BREAKING CHANGE:` footer line in the body | major |
| anything else (`chore:`, `docs:`, `refactor:`, non-conventional) | none |

The type is case-insensitive. The highest bump among all commits since the last
tag wins. If no commit warrants a bump, **no release is created**.

### Squash and merge commits

Each commit is read through its subject **and** every `* <type>: ...` (or
`- <type>: ...`) bullet in its body. A GitHub squash merge lists the PR's
original commits as such bullets, so a PR squashed under a non-conventional
title (e.g. GitHub's default `Feat/drive temperatures (#14)`) still bumps from
the commits inside it. A conventional PR title counts as well; entries that
appear in both the title and the bullets are listed once in the changelog.

Prose lines and indented sub-bullets are not read. GitHub's default
"Merge pull request #NN" subjects match nothing, but with a merge commit the
PR's own commits land on `main` and are counted individually.

`scripts/test_compute_version.sh` covers these rules. It runs in CI and before
every release.

## What a release produces

- Git tag `vX.Y.Z` on the released commit.
- GitHub Release with a changelog grouped by breaking/features/fixes.
- Assets:
  - `engine-linux-x86_64-vX.Y.Z.tar.gz`
  - `engine-windows-x86_64-vX.Y.Z.zip`
  - `engine-macos-arm64-vX.Y.Z.tar.gz`
  - `watch_dog-vX.Y.Z-full.tar.gz` — the whole app with prebuilt `front_panel/dist`
    and engine binaries in `engine/app_linux|app_windows|app_macos`, ready to run
    with `npm ci --omit=dev` (no Rust or webpack needed on the target).
  - `SHA256SUMS`

Version numbers in `engine/Cargo.toml`, `package.json` and `front_panel/package.json`
are injected at build time from the computed version; the git tag is the source of
truth. Engine binaries are not committed to the repository.

## Merging

- **Merge commit (preferred for multi-commit PRs):** every commit lands on `main`
  and can be reverted on its own.
- **Squash:** also computes the right version, as described above, but the PR can
  then only be reverted as a whole.

## Rolling back

Published tags and releases are never moved or deleted.

1. Reinstall the previous `watch_dog-vX.Y.Z-full.tar.gz` from
   [Releases](https://github.com/Z-Oleksandr/watch_dog/releases) and run
   `npm ci --omit=dev` in `front_panel/`.
2. Revert the faulty commit with a `fix: ...` message. Git's default
   `Revert "..."` subject does not trigger a release.

## CI

CI and the audits run on every PR into `main` or `demo_app`, on every push to `main`
and on demand. `engine-macos` runs only on PRs into `main` that change code in `engine/`, and
on demand. Every job fails on a finding, but GitHub only blocks a merge on checks that
are marked as required in the `protect main` ruleset. All of these belong there except
`engine-macos`, which would block every PR it does not run on. The release workflow
does not wait for them.

| Check | Runs | Locally |
| --- | --- | --- |
| `engine` | rustfmt, Clippy, build, tests | in `engine/`: `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace` |
| `engine-check` | type-check on Windows | `cargo check --locked --workspace --all-targets` on Windows |
| `engine-macos` | tests on macOS | on macOS, in `engine/`: `cargo test --locked --workspace` |
| `frontend` | ESLint, Prettier, Vitest, production and demo builds | in `front_panel/`: `npm run check`, `npm run build`, `npm run build:demo` |
| `release-scripts` | ShellCheck, version computation tests | `shellcheck scripts/*.sh`, `scripts/test_compute_version.sh` |
| `audit-npm` | high and critical advisories in shipped packages, critical ones anywhere | in `front_panel/`: `npm audit --omit=dev --audit-level=high`, `npm audit --audit-level=critical` |
| `audit-cargo` | vulnerable and unsound crates; unmaintained and yanked ones are only reported | in `engine/`: `cargo audit --deny unsound` |

The macOS code is compiled by `engine-macos` and the release only, and Clippy runs on
neither. So run the Clippy command of `engine` on a Mac before merging a change of the
code in `engine/`. Bring a PR up to date with `main` before merging, since the tests on macOS do not
run again afterwards.

The audits (`.github/workflows/audit.yml`) also run weekly. New advisories are
reported by Dependabot alerts as soon as GitHub lists them; the weekly run adds
unsound and yanked crates, which often have no alert. GitHub disables schedules in public
repositories after 60 days without activity, but alerts keep working.

The Rust version is pinned in `engine/rust-toolchain.toml` for CI and releases,
and the Node version in `front_panel/.nvmrc`. Generate `package-lock.json` with
npm 11: npm 10 drops the `libc` fields of platform-specific packages.

### Accepting an advisory that has no fix yet

- **Rust:** add the ID to `engine/.cargo/audit.toml` with the reason and a review
  date:

  ```toml
  [advisories]
  ignore = [
      "RUSTSEC-0000-0000", # not reachable: <reason>; review by YYYY-MM-DD
  ]
  ```

- **npm:** `npm audit` has no ignore list. Force a patched version through
  `overrides` in `front_panel/package.json`. If no patched version exists, an
  admin merges past the check and records the reason and a review date in the PR.

## Dependabot

`.github/dependabot.yml` opens monthly PRs for npm, cargo, the Rust toolchain and
GitHub Actions, once a version is 7 days old. Security fixes do not wait for either.
They depend on *Dependabot alerts* and *Dependabot security updates*, which are
enabled under Settings → Advanced Security; the file alone does not turn them on.

- `fix(deps)` PRs update shipped code, so merging one publishes a patch release.
  `chore(deps)`, `chore(deps-dev)` and `ci(deps)` PRs do not release.
- Only the subject of a Dependabot commit counts towards the version. Its body can
  quote upstream release notes. If you add your own commits to a Dependabot PR, use
  a merge commit so that they count too.
- Major updates, and minor updates of shipped packages, arrive as separate PRs. Read
  the changelog and try the panel before merging them.
- `ignore` entries in the file hold back versions that do not fit this project, each
  with its reason. They use `update-types`, which security updates ignore. An entry
  with `versions` would block security updates too.
- `webpack` and `minimizer-webpack-plugin` updates each come in a PR of their own, because
  a new version can rewrite every shipped script. Compare the panel with the release
  before, 3D controls and charts included. Such a PR does not release; the scripts ship
  with the next release.
- Dependabot updates only the crates named in `engine/Cargo.toml`, apart from security
  fixes. Run `cargo update` in `engine/` from time to time for the others.
