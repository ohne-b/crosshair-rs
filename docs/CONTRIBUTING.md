# Contributing

## Open a pull request

1. Start from the latest [`main`](https://github.com/ohne-b/crosshair-rs) (`upstream/main` on a fork).
   We prefer descriptive `feat/` or `fix/` branches, such as `fix/held-key-repeats`.
2. Address **one problem per PR**. Keep commits focused and discuss large
   features or refactors before starting.
3. Use **Conventional Commits** for every commit and PR title. Start with a
   type such as `feat`, `fix` or `docs`. The scope is optional.
   For example, `fix(input): ignore held-key repeats`.
4. [Check your work](#validation) and open a PR against `main`. Explain what
   changed and why, and link any related issue. Describe **what you tested
   and what you observed**. Mention anything you couldn't check.
5. If you used an AI agent, name the model and harness (the tool that ran
   the model) on the last line of the PR description.

For visible UI changes, attach **before and after screenshots** of the same
view to the PR. Use sample designs and hide personal details.

Use a draft for work in progress. You can ask for review while CI runs.
If `main` changes affect your work or cause conflicts, update your branch
and rerun the relevant checks. Maintainers handle review and merging.

[Build locally](#development) · [Architecture](architecture.md) · [Releases](#releases) · [Website](#website)

## Workspace and privacy

- Check `git status` and your diff. Stage only intended files. Preserve other people's
  work and published history.
- Use temporary storage and synthetic profiles. Leave live settings, running
  games and gameplay input alone. Avoid heavy builds during gameplay.
- Keep personal details, machine paths and credentials out of commits, logs
  and screenshots. Never copy CLI credentials into automation.
- Write in English. Keep the README short, preserve credits and licenses,
  and put user instructions in [docs](README.md). Leave contributor tables
  and automated README rewrites out of the project.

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

### Linux development

Use x86-64 Linux, the pinned Rust toolchain, Node 24, CMake, Ninja, Fontconfig,
X11 and Wayland development headers. The [Linux job](../.github/workflows/validation.yml)
lists the build and headless test packages. From the repository root run

```bash
bash scripts/build-linux-sdl.sh
export LIBRARY_PATH="$PWD/target/linux-sdl/lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
export LD_LIBRARY_PATH="$PWD/target/linux-sdl/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
cargo build --locked --release -p crosshair-engine -p crosshair-editor
./target/release/crosshair-editor
```

Use a disposable session for desktop tests. Run `cargo test --locked --workspace`
and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Run
`bash scripts/package-linux.sh` for local Preview packages. Leave signing
variables unset. Keep privileged input and real-game tests separate.

## Validation

For docs, check the wording and links. For code, run the tests closest to
your change and cover new behavior or bug fixes, including failure cases.
For overlay changes, mention any [Windows checks](architecture.md#optional-windows-checks)
you tried. CI can't confirm how a game handles focus, scaling or click-through.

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

## For maintainers

Review the diff, checks and outstanding feedback against current `main`.
Ask for another review when a change could affect saved data, input or updates.
Merge through a PR using a merge commit with a conventional subject and the
PR number, such as `fix(input): ignore held-key repeats (#123)`.
Preserve published history.

For maintainer commits, verify the public `ohne-b` identity and noreply
address. Merging, publishing a release and deploying the site are separate
decisions. Release PRs stay in draft until validation and independent review pass.

## Releases

Pushes, merges and tags never publish a release.

1. Run [Prepare release](../.github/workflows/prepare-release.yml) with the
   version. It updates `Cargo.toml` and `Cargo.lock` and opens a draft
   `feat/release-VERSION` PR. Product crates inherit `workspace.package.version`.
   Check the [Windows version mapping](architecture.md#packaging-and-publication).
2. Review `CHANGELOG.md`. Group related changes from each PR. Give each distinct
   user-facing change a short bullet starting with a type like `feat:` or `fix:`
   and ending with one PR link in parentheses.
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
| `latest.json` | Keep only the Windows installer and verify the [version-bound signature](architecture.md#manifest-and-authenticity). |
| Linux x64 AppImage and Debian package | Match both validated artifacts byte-for-byte. |
| `latest-v2.json` | Match the Windows entry to `latest.json` and check both Linux package signatures, types and release versions. |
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
