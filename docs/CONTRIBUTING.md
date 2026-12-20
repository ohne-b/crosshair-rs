# Contributing

[Build](#development) · [Validate](#validation) · [Review](#independent-review-and-evidence) · [Release](#releases) · [Website](#website)

Keep changes focused. Discuss substantial features or refactors before starting
unless already authorized. Prefer simple solutions and measure performance.
Use English throughout the repository.

- Keep setup links and credits in the short README, user guides in [docs](README.md),
  technical contracts in [Architecture](architecture.md) and release notes in
  [CHANGELOG](../CHANGELOG.md). Preserve logo credits and third-party licenses.
- Keep assistant branding, conversation text, contributor tables, PR tables and
  README-rewriting bots out of the project. [AGENTS.md](../AGENTS.md) points
  coding agents to this guide.

## Workspace and privacy

1. Inspect `git status` and the diff. Preserve unrelated work, settings, credentials,
   logs, profiles and backups. Use a separate checkout if needed. Never reset,
   stash or rewrite someone else's work. Stage only intended files.
2. Before committing, inspect author and committer settings locally. For maintainer
   work, verify the public `ohne-b` identity and noreply address against GitHub
   account information or existing public commits.
3. Keep private names, email addresses, credentials and machine paths out of
   commits, artifacts and review evidence. Never copy CLI credentials into automation.
4. Test with temporary storage and synthetic profiles. Leave running installations,
   real settings and gameplay input alone. During active gameplay, avoid overlay
   runs, input capture and heavy builds.

## Branches, commits and pull requests

Start a descriptive `feat/` or `fix/` branch from current
[canonical main](https://github.com/ohne-b/crosshair-rs). With that repository as `origin`, run

```powershell
git fetch origin
git switch -c fix/short-description origin/main
```

Before final validation and review, fetch again and merge `origin/main`.
Repeat before merging if main advances. For forks, integrate `upstream/main`
and push to the fork. Resolve conflicts and rerun affected checks.

- Use Conventional Commits for commits and PR titles, such as
  `fix(input): ignore held-key repeats`.
- Open a PR against `main`. Never push directly to it. Keep the PR in draft
  while work, checks or independent review are incomplete.
- When authorized, use a merge commit with a conventional subject and PR number,
  such as `fix(input): ignore held-key repeats (#123)`. Avoid the default merge
  subject, squash and rebase. Never rewrite published history or tags without
  explicit authorization.

> [!IMPORTANT]
> Implementation, merge, release and deployment each require separate authorization.

## Development

Use Windows 11 x64, the [pinned Rust toolchain](../rust-toolchain.toml), Node 24,
Visual Studio 2022 C++ build tools and Windows SDK 10.0.26100. For SDL, put CMake
on `PATH` or set `CMAKE` to Visual Studio's `cmake.exe`. The Game Bar build
restores pinned SDK and C++/WinRT packages into `target/`. The XAML designer is optional.

Build both executables together from the repository root.

```powershell
cargo build --locked -p crosshair-engine -p crosshair-editor
./target/debug/crosshair-editor.exe
```

The editor starts its sibling engine. Use **Quit** in the tray to stop both.
Source builds store data in `%LOCALAPPDATA%\crosshair-rs`. Launch at sign-in
and Game Bar require installation.

For interactive testing or measurements, add `--release` to the build command
and run `./target/release/crosshair-editor.exe`. Debug builds make software
rendering and previews substantially slower.

## Validation

Run checks relevant to the change. Add regression tests for new behavior and
fixes, including failure cases. Review the whole diff, relative links and claims.
Run `git diff --check` and, after staging, `git diff --cached --check`.
Simple documentation changes need no application tests.

| Change | Automatic checks |
| --- | --- |
| Markdown only | Neither application nor website workflow |
| Website | [Website validation](../.github/workflows/website-validation.yml) |
| App | [Validation](../.github/workflows/validation.yml). PRs limited to editor UI/features, renderer or share codes skip packaging. Other PRs build Preview. |
| App and website | Both workflows |

Main and manual application validation use full release builds and deployment
tests. Successful CI on the final revision covers that baseline. Rerun affected
checks after fixes or integration with main.

<details>
<summary>Local validation commands</summary>

```powershell
npm --prefix scripts ci --ignore-scripts
npm --prefix scripts test
npm --prefix scripts run validate-workflows
./scripts/validate-sources.ps1
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
./scripts/build-gamebar.ps1 -Test
./scripts/package-windows.ps1 -OutputDirectory target/local-package
./scripts/test-installer.ps1 -ArtifactDirectory target/local-package
```

Choose a fresh package directory. Packaging uses pinned WiX and NSIS tools
and installs nothing. `test-deployment.ps1` runs on a disposable GitHub-hosted
Windows runner. `-Offline` uses verified caches. `-SkipBuild` requires binaries
built with the packaging path remaps and privacy checks.

</details>

<details>
<summary>Missing dependency licenses</summary>

Packaging runs `node scripts/generate-notices.mjs OUTPUT` on locked Windows
normal and build dependencies. Never suppress missing licenses. If a crate
omits one, keep the exact upstream text in a reviewed file and add an entry
to [license-overrides.json](../scripts/license-overrides.json).

```json
{
  "crate@version": {
    "files": ["repository/relative/license.txt"],
    "source": "https://upstream/version/LICENSE",
    "reason": "Why this version needs an override"
  }
}
```

Stale overrides, escaping paths and missing files fail collection. Review the
selected license and redistribution terms separately.

</details>

## Independent review and evidence

Every PR, including documentation, needs a human or separate read-only reviewer
who did not write the change.

- Give the reviewer the goal, acceptance criteria, final revision and diff,
  these instructions and actual validation results. Check correctness, privacy,
  regressions, failure paths, scope, coverage and documentation claims.
- In the [PR template](../.github/pull_request_template.md), record incorporated
  main and tested head SHAs, commands, results, CI links, skipped checks and
  limitations. Record deliberate [manual checks](architecture.md#optional-windows-checks)
  separately. CI alone cannot establish click-through, DPI accuracy, game
  compatibility or accessibility.
- Record reviewer role, revision, findings and resolutions. Explain rejected
  findings with evidence. Have substantive fixes rechecked. Update the PR as
  it changes. Agent review cannot replace required GitHub approvals.
- Keep unresolved blockers in draft. Recheck current main and all requirements
  before an authorized merge.

## Releases

Pushes, merges and tags never publish a release.

1. Run [Prepare release](../.github/workflows/prepare-release.yml) with the
   version. It updates `Cargo.toml` and `Cargo.lock` and opens a draft
   `feat/release-VERSION` PR. Product crates inherit `workspace.package.version`.
   Check the [Windows version mapping](architecture.md#packaging-and-publication).
2. Review `CHANGELOG.md`. Cover each user-facing change with a short typed bullet
   ending in one PR link in parentheses. Group related changes from each PR.
   Stable notes cover everything since the last stable release. The workflow
   adds one comparison link and one issue link, so omit those footers.
3. Review, validate and merge when authorized. Require successful Validation
   on the exact current main commit. If it fails, rerun **all jobs** or start
   a fresh run. The package and checks must come from the same attempt.
4. With explicit publication approval, run [Publish release](../.github/workflows/publish-release.yml)
   from `main` with the version. Use `vMAJOR.MINOR.PATCH` tags with an optional
   SemVer suffix such as `-rc.1`. Only stable versions advance Latest.

The publisher selects the latest Validation run for that commit. It rejects
failed, cancelled, superseded, expired, dirty or PR artifacts. It signs the
validated setup without rebuilding and creates a draft titled `crosshair-rs vVERSION`.

| Draft asset | Verification |
| --- | --- |
| `crosshair-rs-VERSION-windows-x64-setup.exe` | Check integrity with `/S /VERIFYONLY`. Use `/S /EXPORTGAMEBAR` to check the extracted widget against the validated MSIX hash, x64 identity, publisher and version. |
| `latest.json` | Verify the [version-bound signature](architecture.md#manifest-and-authenticity). |
| `SHA256SUMS` | Check the downloaded files against the hashes. |

The workflow downloads and verifies the draft before publishing. Investigate
failed verification in the unpublished draft. Never promote PR builds or
overwrite published tags, versions or assets. CI exercises upgrades on disposable
Windows runners. Updater tests cover verification, cancellation and recovery.
Manual testing is optional.

### Maintainer commands and signing configuration

Keep publication credentials out of PR jobs. Configure scoped secrets through
GitHub and back up keys outside the repository.

| Scope | Name | Value or permissions |
| --- | --- | --- |
| Repository secret | `PUBLISHER_TOKEN` | Contents and pull requests write for release preparation and normal PR validation |
| Repository variable | `CROSSHAIR_UPDATE_PUBLIC_KEY` | Base64 Minisign public key |
| Repository variable | `CROSSHAIR_PACKAGE_PUBLISHER` | Exact [widget publisher](architecture.md#packaging-and-publication), stable across releases |
| `prod` environment, main only | `MINISIGN_PRIVATE_KEY` | Complete unencrypted project key file |
| `prod` environment, main only | `RELEASE_TOKEN` | Owned by `ohne-b`, contents write and Actions read |

Set both public variables before validating a candidate. Packaging checks
compiled values via `crosshair-engine.exe --build-info`. Changing either
requires a new validated artifact. Without them, validation produces Preview
with updates disabled. To build locally with both variables set, run
`./scripts/package-windows.ps1 -ReleaseCandidate`. No private key is needed.
Minisign authenticates updates. The installer has no Windows code-signing certificate.

## Website

Use Node 24 for the Astro site.

```powershell
npm --prefix website ci
npm --prefix website run check
npm --prefix website run build
npm --prefix website run dev
```

Preview at `/crosshair-rs/`. GitHub Pages uses Actions. After merge and separate
deployment approval, run [Deploy website](../.github/workflows/deploy-website.yml)
manually from `main` to publish the [site](https://ohne-b.github.io/crosshair-rs/).
PRs and ordinary pushes never deploy it.
