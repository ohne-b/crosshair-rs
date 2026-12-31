# Agent instructions

Read [Contributing](docs/CONTRIBUTING.md) before planning, editing, testing or
reviewing. Follow its contributor workflow and privacy rules. Use the verified
maintainer identity for maintainer commits. Keep conversation text and assistant
branding out of the repository.

Read the affected sections of [Architecture](docs/architecture.md) before
changing code. Preserve process ownership, input, rendering and persistence.
Discuss substantial changes first unless already authorized. Use measurements to justify performance changes.
Prefer existing code and platform features. Avoid speculative features or crates.

Prefer `feat/` or `fix/` branches and use Conventional Commits for commits and
PR titles. Check the diff before staging and preserve unrelated work.
For agent-assisted changes, end the PR description with the model and harness.
Follow the [release guide](docs/CONTRIBUTING.md#releases) for changelog entries.
Only edit `CHANGELOG.md` when requested.

Keep README a short product introduction with setup links and required credits.
Update it only when essential setup or usage changes; new features and routine
fixes do not need README entries. Put user guides in `docs/`, release changes in
CHANGELOG and technical contracts in `docs/architecture.md`. Write plainly; omit
roadmaps, status reports, exhaustive control lists and repeated UI descriptions.

Keep this entry point short. Extend existing documents rather than creating
alternate instructions or planning files.

Use a separate read-only reviewer for independent review. Share the goal,
acceptance criteria, final diff and actual check results. Summarize changes,
checks, review findings, limitations and Git or PR actions. Get separate
authorization for merges, releases and deployments.
