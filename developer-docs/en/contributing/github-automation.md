# GitHub Automation

AsterYggdrasil uses the [`AsterCommunity/aster-automation`](https://github.com/AsterCommunity/aster-automation) Action pinned to a commit SHA and the organization GitHub App `AsterCommunity Automation` to maintain PR metadata, linked issue lifecycles, aggregated CI diagnostics and default-branch failure issues; product paths, labels, workflows and notice rules live in the default branch's `.github/aster-automation.json`. Automation only consumes GitHub API data and never checks out or runs code from an external PR branch.

Prerequisites: the `AsterCommunity Automation` App must be installed on the AsterYggdrasil repository, and the organization secrets `ASTER_AUTOMATION_APP_ID` / `ASTER_AUTOMATION_PRIVATE_KEY` must be visible to this repository (shared with AsterDrive).

## PR metadata

`.github/workflows/pr-automation.yml` listens on `pull_request_target` and deterministically maintains the following from changed files:

- Language and documentation labels: `Rust`, `TypeScript`, `Documentation`, `Dependencies`
- Product scope labels: existing `Scope:*` (Auth, Yggdrasil Protocol, Profiles, Textures, Texture Library, External Auth, Admin UI, Runtime, Config, Mail, Docs)
- High-risk boundaries: migrations, authentication, CSRF, passkeys, bans, the Yggdrasil protocol and signing, texture storage and workflow changes use `Risk: High`

Automation only maintains labels that file paths can prove. `Priority:*` is inherited only when all closing issues give the same priority; conflicts or missing values are not guessed. The script preserves manually added unmanaged labels.

After a PR links an issue with a GitHub native closing keyword (for example `Fixes #123`), automation adds `Wait For PR` to the issue and `Status: In Progress` when no other status is present. After the PR merges or closes, it removes both temporary statuses when no other open closing PR exists; a successful merge also adds `Merged` to the PR. Whether GitHub closes the issue is still decided by GitHub's native closing semantics.

When an issue is only for acceptance tracking and a merging PR must not close it, use the strict field `Tracking-Issue: #123` in the PR body. Scheduled reconciliation syncs that issue's `Wait For PR` and in-progress status but does not close it; a plain `Related to #123` in the body does not take part in automatic status transitions.

## AI attribution gate

`.github/workflows/ai-attribution.yml` listens on `pull_request_target` and, using the `ai-attribution` mode provided since aster-automation `v0.1.10`, scans every commit message in a PR: when it matches an AI tool's `Co-Authored-By` trailer (a shared list; adding a tool changes the single list in `src/ai-attribution.ts` of aster-automation), or any line with `Generated with`, `Assisted-By` or a bot emoji, it submits a `CHANGES_REQUESTED` review that lists each offending trailer per commit and quotes `.github/ai-policy.md` verbatim (the single source of truth; the AI-Assisted Contributions section of `CONTRIBUTING.md` points to it). The review says how to fix it: rewrite the commit without the attribution and force-push.

Reviews are idempotent per HEAD: rerunning with the same offending commits does not submit another review; when the offending set changes it dismisses the old review and submits a new one; when the head is clean or the PR carries the `Review: Ignore` label it dismisses its own review. It only dismisses the App's own review, never a human's or another bot's, and never approves or merges.

`validate-repository` requires `aiAttribution.policyPath` to point at a tracked file; the `Review: Ignore` label must already exist on the repository.

## Contributor notice

`.github/workflows/contributor-notice.yml` listens on `pull_request_target` `opened`/`reopened` and, using the `contributor-notice` mode provided since aster-automation `v0.1.12`, reads the default branch's tracked `.github/contributor-notice.md` when a PR is opened and posts it verbatim as a comment with a hidden marker, telling contributors the project status, maintenance model and contribution requirements (including obeying the organization engineering rules in `agent-guidelines`). There is only one comment per PR: when the content is unchanged it writes nothing, and when the notice file is updated it edits the automation's own comment in place; it only recognizes comments authored by the bot whose body starts with the marker. `validate-repository` requires `contributorNotice.noticePath` to point at a tracked file.

## CI aggregation and PR Gate

`.github/workflows/ci-diagnostics.yml` re-reads the check status of the PR's latest HEAD after each CI workflow completes:

1. It computes the checks that need to run from the same path filters as the existing workflows.
2. It aggregates the result into the stable `PR Gate` Check Run.
3. While related CI is still running it adds `CI: Running`; once at least one related workflow fully succeeds it switches to `CI: Passed`. Failures, cancellations, a new commit, or PR close/merge clear both CI lifecycle labels; metadata-only changes with no related CI do not add `CI: Passed`.
4. On failure it creates a PR comment with a hidden marker; later runs only update that comment.
5. After a new commit arrives it only handles the current HEAD; results for an old SHA never overwrite newer diagnostics.
6. Once every required check recovers, the comment is updated to resolved.

`PR Gate` only aggregates existing CI and does not rerun tests. When adding or changing a path-filtered workflow, you must update the `workflows` path rules in `.github/aster-automation.json` together; the shared state machine and path matching tests live in `AsterCommunity/aster-automation`, and AsterYggdrasil's `Repository Automation` validates this repository's configuration and workflow static contract. Each `workflows` rule's `paths` must exactly match the corresponding workflow's `pull_request` paths (a workflow without paths filtering is written as `["**"]`); workflows triggered only by tags, releases, schedules or manually must not be listed in `workflows`, or the Gate waits forever for a run that never happens.

The managed block of `disallowed-methods` in `clippy.toml` takes `AsterCommunity/aster-automation`'s `contracts/clippy-disallowed-methods.json` as its single source of truth, and decides which entries are needed from the `aster_forge_db` version locked in `Cargo.lock`. `Repository Automation`'s `validate-repository` fails when the block is out of sync or edited by hand; the `clippy-contract` job of `Repository Reconciliation` checks the default branch every hour, opens or refreshes the `aster-automation/clippy-contract` PR on mismatch, and closes it automatically once in sync. Never edit the managed block by hand; when you truly need a disallowed entry, use `#[expect(clippy::disallowed_methods, reason = "...")]` at the call site.

`codecov.yml` must be byte-identical to `AsterCommunity/aster-automation`'s `contracts/codecov.yml`: the `target: auto` patch and project status, `require_ci_to_pass: true`, `carryforward` for the `rust`/`frontend` flags, and the ignore list for generated code and fixtures are all declared in the repository rather than only in Codecov defaults. `Repository Automation`'s `validate-repository` (`codecovContract`) fails when the file is missing or modified; fix it by running `node scripts/codecov-contract.ts sync <repository>` with the pinned aster-automation revision. Change thresholds only in aster-automation's contract, never in this repository's copy alone.

Error classification must be based on structured information (variants, `StorageErrorKind`, error codes, `DatabaseErrorKind`, etc.) and must not read rendered error text. `Repository Automation`'s `validate-repository` scans non-test Rust code according to `messageClassificationGuard.paths` in `.github/aster-automation.json`, rejecting classification checks such as `contains`/`starts_with`/`ends_with`/`find` or comparisons with string literals on `error.to_string()`, `.message()`, `format!`-produced error text, or variables named `message`/`msg` (rules in the Message classification guard section of the aster-automation README). Where structuring truly is impossible (for example an upstream returns only text), write `// aster-allow(message-classification): <reason and tracking issue link>` on that line, above the statement, or above the enclosing `fn`; markers without a reason or no longer covering any hit fail as well, and should be removed when the tracked issue is fixed.

Test-only features (`test-support` and `database-container-tests` of `aster_forge_db`; the list lives in `contracts/test-only-features.json` of aster-automation) may only be enabled in `[dev-dependencies]`. When `.github/aster-automation.json` configures `testOnlyFeatureGuard`, `validate-repository` runs `cargo tree --edges features,normal --all-features --target all` to inspect the normal dependency graph of every workspace member; if any member (directly, through another member or through its own feature forwarding) enables these features it fails and reports the member and enabling path (rules in the Test-only feature guard section of the aster-automation README). Test helper crates that are not published must set `publish = false` and be explicitly excluded by package name in `testOnlyFeatureGuard.exclude`.

## Default-branch and scheduled workflow failures

When the default branch or a scheduled workflow fails, automation derives a stable fingerprint from `workflow + branch + failed job set`:

- The first failure creates an issue with `CI: Failure`.
- The same fingerprint failing again updates the existing issue and its occurrence count.
- Runner, Docker, network, disk or timeout signals also add `CI: Infrastructure`.
- The same fingerprint reaching three occurrences adds `CI: Flaky`.
- The issue explicitly records `awaiting_verification`, `recovering` or `recovered`, plus the branch's current latest commit.

## Permissions and security boundaries

- Both `pull_request_target` and `workflow_run` only check out the default branch.
- The checkout action is pinned to a commit SHA and sets `persist-credentials: false`.
- Shared Actions are pinned to full commit SHAs; the target repository configuration is confined to `GITHUB_WORKSPACE` and validated before any API write.
- The App token action is pinned to a full commit SHA; the short-lived token is scoped to this repository and revoked automatically when the job ends, and the App private key exists only in the organization secret.
- The App installation token requests only Actions read, Checks write, Contents read, Issues write and Pull requests write; it is not granted administration, workflow, secret, member, deployment or Contents write permissions.
- Titles, bodies, file paths, logs, job names and external links are all treated as untrusted input and never concatenated into shell commands.
- Model analysis takes no part in merge gates, product priority, automatic issue closing or release decisions.

## master branch protection (recommended)

AsterDrive's `master governance` ruleset applies to `refs/heads/master`: PRs required, at least one approval, all review conversations resolved, `PR Readiness` successfully published by the Automation App, linear history, and admin retains always bypass. AsterYggdrasil has not enabled an equivalent ruleset yet; when it does, copy Drive's configuration (see the ruleset settings in the `AsterDrive` repository). A ruleset is the enforcement layer; automation never merges, approves, dismisses reviews or modifies rulesets on its own.
