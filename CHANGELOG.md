# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Authenticated site-scoped texture image endpoints for the panel** — The web panel consumed the Yggdrasil protocol byte routes so far, so after #258 a user's own private unbound wardrobe texture and admins' PendingReview, Rejected, and Withdrawn review material rendered as broken images (the serving judgment correctly answers 404 there — the panel was freeloading on the launcher's protocol surface). Four authenticated endpoints keyed by texture id, judged by identity instead of the public serving grant: `GET /api/v1/wardrobe/textures/{id}/image` and `/preview` (session auth plus ownership, `texture.user_id == caller`) render the owner's textures whatever their visibility or library state, and `GET /api/v1/admin/textures/{id}/image` and `/preview` (texture-library operator scope) render review material in every state. All four answer `Cache-Control: private, max-age=86400` — never shared caches or CDNs — with an ETag over the texture hash, and previews keep the public route's 202 + `Retry-After` contract while the render task runs. The panel-facing metadata projections stop emitting protocol URLs: wardrobe metadata carries the site-scoped pair and the admin library and report-snapshot projections carry the admin pair, while the public catalog keeps the protocol pair (its content is Published, which the protocol route serves) and the Yggdrasil profile responses and bound-profile DTOs stay untouched — launchers keep consuming the same URLs. Panel pages need no change: the DTO field names are unchanged and the `<img>` requests are same-origin cookie sessions. (#261)

### Changed

- **Breaking: the texture `visibility` field is removed — publicness is the library round** — The `visibility` column (Public/Private on `minecraft_textures`) promised a publicness the serving judgment never delivered: #258 made serving `active binding OR Published round`, so a Public unpublished unbound texture answered 404 while a Private bound one served normally. The column, the `MinecraftTextureVisibility` enum, and every wire surface that carried it are gone: the migration `m20261220_000001_remove_texture_visibility` drops the column (beta.3 shipped it as `m20261129`, so this is a new migration; down restores the column with the `private` default), texture payloads no longer carry `visibility`, the wardrobe PATCH rejects nothing but ignores nothing either — the field is gone from the update request, the wardrobe upload multipart form, and the admin library listing query, and the generated API types change accordingly. Submission to the public library is itself the intent to publish: the `texture_library.texture_not_public` wire code retires with its precondition, and switching visibility to private no longer withdraws a library entry — withdrawal is the explicit library-submission `DELETE`. Frontend upload dialogs drop the visibility toggle, wardrobe/admin surfaces drop the visibility badges, filters, and columns. (#264)

- **Direct object-storage texture links now warn at startup instead of passing silently** — The `yggdrasil_texture_public_base_url` setting keeps working (uploaded texture properties return `{base}/{storage_key}` URLs, the bandwidth-offload path), but direct links bypass the server, so withdrawal, visibility and moderation decisions no longer apply to the bucket's content — under content addressing a withdrawn texture stays reachable as long as its object exists. While the setting is configured, startup logs a prominent `tracing` warning stating this, and the configuration guides (zh/en) carry the tradeoff explicitly: deployments that need origin-level revocation must not configure it. (#245)

- **Breaking: `.env` loading removed** — The process no longer loads a `.env` file at startup. Configuration has two supported channels: `config.toml` and the `ASTER__*` environment-variable overrides; `.env` was a third channel that bypassed the configuration system by mutating the process environment, and an unreadable `.env` could start the process with an environment the operator did not expect (internal review 2026-12). Move the entries into `config.toml` or the service environment (`ASTER__SERVER__PORT=…` and so on). The `dotenvy` crate is now denied at the dependency level (`cargo-deny`), so reintroducing a dotenv loader fails the build.

### Fixed

- **Public texture bytes and previews now honor consumption and withdrawal** — `GET /api/yggdrasil/textures/{hash}` served the bytes of any uploaded texture by hash with a year of `immutable` caching, so a withdrawn texture stayed downloadable forever and Private, unpublished or rejected content leaked to anyone holding the hash. The byte layer now judges consumption semantics instead of raw visibility: the hash serves when an active profile binding references it (protocol consumption — uploads default to Private and launchers load Private-bound skins) or its library round is Published, judged per request before any cache is consulted; everything else answers a plain 404 without cacheable headers. The `/api/v1/texture-previews/{hash}/…` route runs the same judgment before serving or enqueueing a render; embedded default skins keep serving. Owner-facing wardrobe and admin paths keep their own scoping. Texture and preview responses now cache for one day (`public, max-age=86400, immutable`): hash URLs stay content-addressed and immutable for the content, and the shorter horizon caps how long withdrawn content can linger at caches that adopt the new response — copies already held under the previous one-year response keep their original TTL (RFC 9111), so deployments that must purge sooner evict at the edge. (#245)

- **Admin library takedowns now release profile bindings** — Taking a published texture down administratively left every profile binding intact: violating content stayed worn and its URL kept resolving. Both admin takedown paths — `POST /api/v1/admin/texture-library/rounds/{round_id}/unpublish` and an upheld texture report (`…/reports/{id}/accept`) — now release every profile binding of the texture in the same transaction as the takedown and evict the affected profiles' cached textures properties; the unpublish audit entry records `released_profile_binding_count`. A user's own library withdrawal keeps wearing intact. Re-equipping a library-withdrawn texture is refused (bind and upload+bind answer `403 wardrobe.texture_library_withdrawn`) until it is resubmitted — the round status does not distinguish a moderation takedown from a self-withdrawal, so a self-withdrawn texture that was deliberately unbound also needs resubmission before rebinding; already-bound slots are untouched. Deployments that expose a public object-storage base URL (`texture_public_base_url`) bypass the server for bytes entirely; origin-level withdrawal cannot apply there. (#245)

- **Forwarded-texture tickets expire** — The signed tickets in forwarded texture URLs (`/sessionserver/session/minecraft/forwardedTextures/...`) carried no `exp` claim and the decoder disabled expiry validation, so a leaked ticket authenticated proxy fetches forever. Tickets now expire one day after signing — launchers fetch the texture right after the profile response and the fetched PNG response is cached long-term, so the ticket only has to cover the first fetch — and the claim is required on validation, which also retires tickets issued before this change. (#251)
- **Yggdrasil protocol errors no longer carry internal error text** — An internal failure on a protocol endpoint surfaced the internal error's own message (driver, configuration, or validation text) to launchers inside an `InternalServerError` body. Every internal error now maps to the protocol's stable internal-error name and canonical text; the full detail is logged server-side at the mapping point, together with the launcher-visible message, so server logs explain what a launcher saw. The response envelope is unchanged. (#251)
- **Dropped audit entries are visible in the diagnostics health report** — Forge's audit writer counts the records it refuses (queue full, writer stopped), but nothing read that status, so silently dropped audit entries were undetectable. The diagnostics health scope now reports an `audit` component built from the writer's counters: any refusal or failing write lane degrades the component, and the counts are named in the report. (#251)
- **Mail template registry inconsistencies refuse startup** — The built-in mail template catalog's consistency check was documented as a startup step but only tests ran it. Startup now validates the registry and refuses to boot with an actionable config error, so a registry defect fails once at boot instead of at every affected mail flow. (#251)
- **Admin PATCH explicit `null` now clears nullable provider fields as documented** — The sixteen nullable fields of the external auth provider update deserialized an explicit JSON `null` as "keep the stored value": serde's `Option` path intercepted the `null` before the three-state `NullablePatch` semantics ran (#236). Every nullable PATCH DTO — the provider update, the user ban update (`public_reason`, `admin_note`, `expires_at`) and the wardrobe texture display-name fields — now carries the bare `aster_forge_api::NullablePatch<T>` with `#[serde(default)]`, the one shape Forge kept after it removed `deserialize_nullable_patch_option` (AsterForge#897): a missing default fails loudly on `{}`, an explicit `null` reaches `NullablePatch::Null` (clear) and an omitted field stays `Absent` (keep). Wire-layer deserialization tests pin the three states for both admin request bodies.
- **Launcher client tokens are stored sealed, not in plaintext** — The `yggdrasil_session_extras.client_token` column held every launcher's `clientToken` verbatim, the one remaining plaintext secret at rest (AGENTS.md requires tokens at rest hashed or encrypted; review finding M1). The authlib-injector protocol needs the original value back (a `refresh` echoes it), so it is sealed with `secrets.master_key` like the other product secrets, bound to the session's `sid` — not hashed. Migration `m20261220_000001_seal_client_tokens` stages the stored plaintext tokens, empties the column, widens it to the envelope's size class (`text`/`mediumtext`), and the same startup run seals the staged tokens; a beta.3 database upgrades on first start with no visible behavior change. Protocol tests (authenticate/refresh/validate/invalidate echo and comparison) pass unchanged. (#244)
- **Public provider list by kind no longer reports a total it does not show** — `GET /api/v1/auth/external-auth/{kind}/providers` applies the registered-driver restriction inside the query, so `total` and `items` come from one filter. Previously a provider kind without a registered driver (possible in builds compiled with fewer provider features) made the page report `total` counting its enabled providers while returning no items. (#237)

## [v0.1.0-beta.3] - 2026-12-19

### Release Highlights

**beta.3 is the first release running on the Forge account kernel.** Accounts, sessions, mailed links, invitations, audit, sealed secrets and background tasks now live on AsterForge's shared tables. Read the upgrade guide (Deployment → Upgrading to Forge beta.1) before upgrading: it is a maintenance-window upgrade, and everyone signs in again.

- **Forge account kernel adoption** — registration, activation, password reset and email change run on Forge's account flows, external sign-in on Forge's external flows, invitations are mailed through Forge's outbox, and panel and launcher sessions are Forge's sessions. External sign-in, invitations and the kernel's account primitives are in place (the kernel's lock order already reserves the MFA stage; the panel does not use it yet).
- **Admin prove/unprove of the email standing** — the user detail page can assert or withdraw an address's proof; unproving ends the sessions and the outstanding links, and the initial administrator's proof can be asserted but never withdrawn (#132)
- **Mails greet recipients by their profile display name** — greeting mails and the envelope's To name resolve the display name first and fall back to the username (#131)
- **Strict email-change binding** — a pending email change is tied to the confirmed address it was asked from; an administrator's address move drops the change and its link stops working (#138)
- **Workspace lint floor** — `arithmetic_side_effects`, `indexing_slicing` and `string_slice` are denied workspace-wide, and meeting the floor caught and fixed two real 2D-render defects

### Added

- **Admin user list filters by email standing** — `GET /api/v1/admin/users` accepts `standing` (`awaiting_activation` | `unchecked` | `assumed` | `proven`; `proven` is the verified address), combinable with the role and status filters, and the listing's `total` counts the filtered page. The admin users page gains a fourth filter select next to role and status. (#132)

- **User detail shows when the address was proven** — The admin user detail sidebar shows the verification time (`email_verified_at`) under the standing badge whenever the address is proven. The field was already in the admin user payloads. (#132)

- **Admin override of the email standing** — The admin user detail page gains two explicit actions on the address's standing, `prove` and `unprove`, next to the standing badge: proving asserts the address is owner-controlled from any standing (an account awaiting activation leaves its wait and may sign in at once; nothing else changes), unproving withdraws the proof — the account falls back to `unchecked`, `email_verified_at` is cleared, every session and every outstanding reset and email-change link ends, and sign-in stays open (locking the account out is a disable, not an unprove). The standing and the address (or an activation) are decided in separate requests. Unproving the initial administrator (the instance's first account, its recovery anchor) is refused with `403 auth.initial_admin_email_standing_blocked`; its proof may be asserted. The reset of an unproven address follows the owner's re-verification path: the credentials that need no sign-in go first and the mailed link proves the address again. Audited as `admin_prove_email` / `admin_unprove_email`. The `PATCH /api/v1/admin/users/{id}` request accepts `email_standing: "prove" | "unprove"`. (#132)

- **Audit log CSV export** — `GET /api/v1/admin/audit-logs/export` streams every audit entry matching the listing's filters as CSV, newest first, page by page without loading the log into memory; it needs the same permission as the listing. The rows, the paging and the cell encoding (RFC 4180 quoting, formula neutralization) are AsterForge's; the columns add the actor's username and the details payload. The admin audit page gains an Export CSV button. (#93)

- **Texture search** — The public texture library, the wardrobe and the admin library listing accept `q`: one case-insensitive substring matched against the display name, tag names and the uploader's username and display name (never e-mail). Results are ranked display name, then tag, then uploader, then newest; the cursor gains `rank`, sent back as `after_rank` (required with `q` when paginating, rejected without it). Blank `q` keeps the existing listing; `keyword` stays as a filter. Migration `m20261201_000001_texture_search_indexes` adds database-maintained indexes (SQLite FTS5 trigram tables with triggers, PostgreSQL `pg_trgm` GIN indexes — it installs the `pg_trgm` extension, MySQL ngram `FULLTEXT` indexes created without stopwords); it is reversible. Visibility and moderation filters stay in the query, so public library search never shows private, unpublished, rejected or withdrawn textures (owners still find their own, and the admin listing all). Startup refuses a schema with missing search indexes or triggers, or SQLite without FTS5 trigram support. Chinese text is searchable on every backend; accents are significant on SQLite and PostgreSQL and follow the column collation on MySQL. The library page's search box uses `q`. (#115)

- **Configurable frontend roots** — A static `[frontend]` section replaces the hard-coded `./frontend-override` directory: `app_dir` replaces the embedded app, `landing_mode = "builtin" | "dir" | "disabled" | "redirect"` with `landing_dir` / `landing_redirect_url` controls the landing page, and `landing_csp` sets the landing page's CSP. A configured directory replaces its side wholesale instead of being filled in per file from the embedded build; lookups are confined to the canonical root (symlinked roots allowed, escaping symlinks and dot-files refused). See the new Custom Frontend guide. `./frontend-override` is still honoured for this release with a deprecation warning and will be removed in the next one; builds placed there must be rebuilt for the `/app/` base.

- **Offline database migration** — `database-migrate` copies all instance tables between SQLite, PostgreSQL, and MySQL 8.0.19+, with read-only preview/verification, explicit write confirmation, exclusive target apply, atomic batch checkpoints/resume, sequence reset, and row-count/unique/foreign-key checks. Like Drive, apply creates its CLI-private checkpoint table on demand outside product migrations. Sources must have current product schemas and stable primary keys; SQLite endpoints must be persistent files, and PostgreSQL targets require direct connections or session pooling. SQLite read-only inspection may create WAL sidecars. Lossy conversions, unsupported schema semantics, and incomplete finalization block migration or cutover readiness. Reports distinguish skipped constraint checks from zero conflicts and direct superseded migrations to a fresh empty target rather than an impossible resume. URLs support environment input and are redacted in reports, errors, and checkpoints. Texture objects are not moved; storage keys are preserved. (#69)

- **Backend-owned permission labels** — Permission label translations now live next to the descriptors in the model crate and are served by `GET /api/v1/permissions/localizations?locale=` for any signed-in account. Locales resolve exact, then parent tag (`zh-CN` → `zh`), then `en`; responses report `requested_locale` / `resolved_locale` and carry a strong ETag with `304 Not Modified` and `Cache-Control: private, no-cache`. A missing or drifting translation fails startup instead of reaching users. The panel installs the bundle per language and falls back to its static keys, then to the descriptor's English `label`. Descriptor `label` values now come from the same table, so some English labels change (for example `Overview` → `Admin overview`). (#47)

- **Build identity** — `aster_yggdrasil version [--json]` reports the package version, Git revision and working-tree state when known, target, profile, compiled features, and build time without loading instance configuration. Like AsterDrive, Cargo watches `src/`, `crates/`, known Git files and Git metadata; commits and explicit revision overrides refresh the identity, while `target/` artifacts and newly created root-level scratch files do not trigger it. (#68)

- **Confirm it's you** — An operation that needs a recent sign-in (adding a passkey, linking an external account, asking for a new email address) no longer needs a new sign-in: `POST /api/v1/auth/reverify` with `{password}`, or `POST /api/v1/auth/reverify/passkey/start` and `/finish` with one of the account's passkeys, confirms the signed-in session, which then counts as just signed in; the client repeats the operation. No session ends and no cookie or token changes. A wrong password counts toward the sign-in's failure backoff; a session that has ended answers `401 auth.sign_in_again`. Recorded in the audit log as `user_reverify`. `GET /api/v1/auth/me` adds `recent_until` (until when the session counts as recently signed in, `null` once it no longer does) and `now` (the server's time, to compare it with), so a client can ask for the confirmation before it opens such a form. Changing the password no longer needs a recent sign-in: the current password proves who asks.

- **Verify the current email** — An address nobody proved yet (the first administrator's, or one an administrator created) can be verified from the settings page: it mails a link to the current address, and opening it while signed in proves it: the address stays as it is and no change notice goes out, and the audit log records `user_email_proven`. It asks for no recent sign-in. The settings page shows the address's standing, and offers resend and cancel only while a change is pending.

### Breaking Changes

- **The unused `auth.mfa_secret_key` is removed** — The key was generated on every first start, written to `config.toml` and meant to be kept and backed up, but no release ever read it: Yggdrasil has no MFA (panel MFA stays deferred to its own work). The first start removes the key from `config.toml` (the previous file is kept as `config.toml.bak-*`), and an environment variable that still sets it, `ASTER__AUTH__MFA_SECRET_KEY`, refuses the startup until it is unset. When MFA returns, it declares its own key with a clear purpose rather than reusing this one. (#172)

- **Operators administer ordinary users only** — An operator with the users permission manages ordinary users: it can change, disable, delete, sign out and ban them, and create and invite ordinary users. It can't change an administrator, another operator or its own account through the admin API (its own account is changed in its personal settings), can't change anyone's role or permissions, and can't create an administrator or an operator: those answer `403`. The same rule covers what an account owns: an operator with the profiles or texture library permission renames and deletes the Minecraft profiles, removes the profile textures, and deletes the textures (by hash or from the texture library) of ordinary users only; for the resources of an administrator or an operator these routes answer `403`. Administrators manage each other, their password, email address and username included; only the last active administrator can't be disabled, demoted or deleted. Operators no longer receive the settings scope: the settings (`/api/v1/admin/config`) and the session forward servers (`/api/v1/admin/yggdrasil/session-forward-servers`) are for administrators only, the permission is gone from the operator permissions, and the upgrade removes it from the operators that held it (their other permissions stay). The admin panel offers only the account actions the signed-in staff may take and hides the settings and session forwarding from operators.

- **Startup refuses the sample secrets shipped in config.example.toml** — `auth.jwt_secret` and `secrets.master_key` are refused when they keep a value an example configuration shipped, whether from `config.toml` or from `ASTER__AUTH__JWT_SECRET` or `ASTER__SECRETS__MASTER_KEY`, compared without surrounding whitespace or quotes and in any letter case. The error names every such secret with its variable and never the value: remove it from `config.toml` or unset the variable, and the next start generates a random one and writes it back (every instance sharing the database needs the same value). `config.example.toml` no longer ships values for these secrets, and `database-migrate` refuses such a value for `--master-key` (`ASTER_CLI_MASTER_KEY`). A deployment that kept the example's `jwt_secret` is refused until the line is removed; the generated secret ends the old sessions, and this release signs everyone in again anyway.

- **Player names are unique ignoring case; case-only duplicates refuse the upgrade** — Two Minecraft profiles whose names differ only in letter case (`Steve` and `steve`) refuse the upgrade: the error lists every group with the profiles' ids and stored names, together with the usernames that differ only in case, and nothing is changed or renamed. Rename all but one profile of each group before upgrading, in the previous release's admin panel, or with `UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;` in a database client, also after a refusal. The rows to fix are printed to stderr, not to the log. The upgrade guide lists the step. (#174)

- **One external-login callback URL for every provider** — Every external sign-in provider now comes back to `GET /api/v1/auth/external-auth/callback`; the per-provider `/api/v1/auth/external-auth/{kind}/{provider}/callback` is removed (it answers 404), with no redirect from it. The provider is the one the sign-in started with, read from the login flow the callback consumes, and the code is exchanged with the redirect URI that flow stored. Before upgrading, add `https://<public origin>/api/v1/auth/external-auth/callback` to the redirect URIs of every OIDC/OAuth2 client registered at the identity providers, and remove the old per-provider URIs afterwards; sign-ins started before the upgrade restart. The admin provider API answers the URL as `callback_url` (`null` while no public site URL is configured), and the admin panel shows and copies it instead of building one in the browser. The generated SDK's operation `auth_external_auth_finish_login` takes no path parameters any more. (#194)

- **AsterForge comes from a git commit until its beta.1 is published** — This release depends on AsterForge through one git commit, pinned in `Cargo.toml` for every `aster_forge_*` crate, because AsterForge 0.1.0-beta.1 is not on crates.io yet. `Cargo.lock` resolves the crates from that commit, and `deny.toml` allows exactly the AsterForge repository as a git source. Building from source therefore needs access to GitHub as well as crates.io. Once AsterForge 0.1.0-beta.1 is published, the dependency switches back to crates.io.

- **MySQL 8.0.19 or newer; MariaDB and TiDB are refused** — The service checks the database server when it connects, before any migration runs: MySQL older than 8.0.19, MariaDB (even behind a `mysql://` URL), TiDB, and a server whose version cannot be read refuse to start with an error naming the reason. AsterForge needs `CHECK` constraints (enforced from MySQL 8.0.16) and row constructors in derived tables (8.0.19); MariaDB and TiDB number their versions differently and their expression indexes and these features are not compatible. `database-migrate` asks for the same 8.0.19 on both MySQL endpoints (it accepted 8.0.13 before). PostgreSQL and SQLite are unchanged. See the supported databases table in the deployment overview.

- **The admin API takes the `api` tier; the `write` tier is gone** — An admin page loads several lists at once, and the admin API's own `[rate_limit.write]` tier (burst 10, then one request per 2s per client IP) answered `429` during normal use. The admin API (`/api/v1/admin/*`) now draws from the `rate_limit.api` bucket with the rest of the signed-in API (burst 120, then one per second by default), reads and writes alike. `[rate_limit.write]` is removed: the first start deletes it from `config.toml` (backup `config.toml.bak-*`), and an `ASTER__RATE_LIMIT__WRITE__*` environment variable refuses startup. Sites that relied on the tighter admin limit can lower `rate_limit.api`, which applies to the whole signed-in API.

- **`/auth/me` names the address's standing and a pending change** — The signed-in user (`GET /api/v1/auth/me`, and the invitation acceptance answer) drops `email_verified` for `email_standing` (`awaiting_activation`, `unchecked`, `assumed` or `proven`, the values the admin user list already shows, under the schema now named `UserEmailStanding`) and `email_change_pending`. The first administrator's address is `assumed` (setup mails nothing), which the settings page used to show as unverified. Resending an email change with none pending answers `404 auth.email_change_not_pending` instead of the generic `not_found`, and cancelling one answers `{ "cancelled": bool }` (whether one was pending) instead of a fixed message. Confirming an email change (`POST /api/v1/auth/email/change/confirm`) may now answer `proven` (the link was for the current address) besides `changed` and `choose_another`. Clients that read `email_verified` read `email_standing == "proven"` instead.

- **Accounts, sessions and their flows move onto AsterForge beta.1** — Read the new upgrade guide (Deployment → Upgrading to Forge beta.1) first. Stop every instance before upgrading (no rolling deploy) and plan a maintenance window; back up the database and the object store (the migrations are irreversible).
  - Everyone signs in again, in the panel and in launchers. Activation, password reset and email change links mailed before the upgrade are void, their unsent mails are dropped, and pending email changes are dropped: request new ones. Unaccepted invitations are voided on upgrade and their unsent mails dropped; admins re-send them. External sign-ins in progress restart. Mails stuck in `processing` are dropped.
  - Usernames become lowercase. An upgrade with usernames that differ only in case is refused, listing them; rename by hand first.
  - The first account is no longer special: administrators manage each other, and only the last active administrator cannot be disabled, demoted or deleted.
  - An administrator's `PATCH /api/v1/admin/users/{id}` with `must_change_password: false` clears a required password change (with a temporary password in the same request, that password signs in without the change).
  - A sign-in older than ten minutes answers `403 auth.recent_sign_in_required` to adding a passkey, linking an external account (was `401`) and asking for a new email address (was `401 auth.sign_in_again`); confirm with `POST /api/v1/auth/reverify` and repeat. Resending, confirming and cancelling an email change still answer `401 auth.sign_in_again` for an ended session.
  - Registration with activation on answers a taken address like a free one ("check your mail"; the address's owner gets a notice). Activation takes the link and the account's password (`POST /api/v1/auth/register/activate`) and signs in; `GET /api/v1/auth/contact-verification/confirm` is removed. A password reset signs in for an access review; resetting an account whose address was never confirmed also removes its passkeys, linked sign-ins and launcher sessions (`GET /api/v1/auth/password/reset/preview` tells the page). Changing your own password keeps the current session and ends every other one. The email change gains `DELETE /api/v1/auth/email/change` (cancel) and `POST /api/v1/auth/email/change/confirm` (in a signed-in session).
  - The access review after a reset is finished with `POST /api/v1/auth/access-review/finish`; when no review is due it answers `409 auth.access_review_not_due` and changes no cookie, and clients just continue.
  - Invitations are mailed only: an invitation's link goes to the invited address and nowhere else. The create answer no longer carries `invitation_url` or `mail_queued`, the admin panel no longer offers to copy the link, and inviting is refused while a link cannot go out: `503 mail.not_configured` without mail delivery, `503 config.public_site_url_required` without `public_site_url`. The invitation list's items name `ended_at` instead of `accepted_at`, `revoked_at` and `updated_at`, and an accepted invitation keeps no address (the account has it).
  - An account created by accepting an invitation starts with a proven address: only the mail to that address carried the link.
  - The invitation codes `auth.invitation_invalid`, `auth.invitation_expired`, `auth.invitation_accepted` and `auth.invitation_revoked` are merged into `auth.link_not_valid`, the answer of every link that does not work any more.
  - Mailed links carry their secret in the URL's fragment (`/app/activate#token=…`, `/app/reset-password#token=…`, `/app/confirm-email#token=…`, `/app/invite#token=…`) and point at the public site URL the request names.
  - Deleting a user ends their sessions, launcher sessions, passkeys and linked sign-ins at once and frees the name; a background task (the account purge, `com.astercosm.forge.auth.account_purge`, in the task list) removes their profiles, textures and avatar. Administrative changes and deletions are audited in the same transaction, with the administrator as actor.
  - Settings that only work through mail need mail delivery: turning on `auth_register_activation_enabled` or `auth_email_code_login_enabled` is refused until `mail_smtp_host` and `mail_from_address` are set, and clearing either mail setting is refused while one of those switches is on. The upgrade turns such a switch off once if it is stored on without mail delivery, with a warning in the server log naming it. Accounts already awaiting activation are recovered with **Activate account** on the admin user page (`PATCH /api/v1/admin/users/{id}` with `activate: true`).
  - Mailed links point at `public_site_url`. While it is not configured, a request that would mail one (a registration awaiting activation, a reset, an email change, an activation resend) answers `500 config.public_site_url_required`, as before, and the panel hides the reset and email change entry points (the public `mail_delivery_configured` flag becomes `mail_links_available`: mail delivery and `public_site_url` both configured). The settings page refuses to turn `auth_register_activation_enabled` on while `public_site_url` is empty, and to clear `public_site_url` while it is on. A site that stores that combination still starts, with an ERROR in the server log naming the setting: set the public site URL after upgrading; until then, registration activation, password reset and the like return a config error.
  - Mail sent and delivery failed audit entries carry `details.correlation_id`, the same key as the request-side entry that queued the mail.
  - A mail the SMTP server refuses permanently (a 5xx reply other than an authentication failure), or one with an unparsable recipient, fails on its first attempt instead of being retried until its attempts run out.
  - The admin overview's active launcher token count includes tokens that are temporarily invalid after a profile rename: they are still live sessions.
  - Sign-in refusals answer one `auth.credentials_failed`; disabled and pending accounts no longer have distinct codes, whether or not the password is correct. Legacy password hashes are upgraded on the next sign-in.
  - Setting bounds: access and refresh token lifetimes ≤ 365 days; link lifetimes ≤ 30 days; cooldowns ≤ 1 day; CAPTCHA lifetime ≤ 1 hour; audit retention ≤ 36500 days (`0` keeps forever); task retention in whole days (`0` keeps forever); maintenance interval 60 seconds to 1 day. **The activation link lifetime (`auth_register_activation_ttl_secs`) is at least 10 minutes; a change applies to the next registration.** An out-of-range stored value refuses startup, naming the key, except the maintenance settings the upgrade converts first (see the maintenance-settings entry).
  - Invalid `trusted_proxies` entries and rate-limit tiers that cannot be represented refuse startup; the Redis eviction policy is checked. Master keys with leading or trailing whitespace are refused. `config.toml` is rewritten on the first start (backup `config.toml.bak-*`); `ASTER__CONFIG_SYNC__TOPIC` is refused. Database errors no longer expose driver text.
  - External sign-in: no automatic linking by email address (a taken address answers "sign in and link"); `auto_provision_enabled` becomes the account creation mode and `auto_link_verified_email_enabled` is removed; a trusted Microsoft tenant is stored as its tenant UUID (enable the `xms_edov` optional claim); provider routes are admin-only, so operators lose the external-auth provider scope; provider secrets are stored encrypted. `require_email_verified` is removed too (whether a provider vouches for an address follows its verified claim, its new authoritative domains and its kind). Provider client secrets are stored encrypted with the new `[secrets] master_key`, generated on the first start: every instance of a database needs the same key, and `database-migrate` takes it as `--master-key`. Linked identities are removed with their provider.
  - An external sign-in provider whose stored options are corrupt refuses sign-in (`external_auth.provider_misconfigured`) until an administrator fixes it; the admin provider list marks it (`options_unreadable`), and saving its options repairs it.
  - The SMTP password and the Yggdrasil signing key are stored encrypted with `[secrets] master_key` too; the first start encrypts the existing values. The admin API never returns them and reports only whether each is set (`sealed`); the SMTP password is replaced or cleared from the settings page, the signing key only by its rotate action, and the signing public key is no longer written directly. Losing the master key means entering the SMTP password again and rotating the signing key.
  - External sign-in pages: the password link on the login page is gone. When an account here already has the address, its owner signs in and links the external account on the new link page (`/app/external-auth/link`); an address the provider can't vouch for is confirmed by mail on `/app/external-auth/confirm-email`, in the browser that started the sign-in. API: `POST /api/v1/auth/external-auth/password-link` is removed; `email-verification/start` takes `{pending, email}` and `email-verification/confirm` is a `POST` with `{pending, token}`; new `GET`/`POST /api/v1/auth/external-auth/link` (its description names the reported address as `address: {kind, email}`, `kind` one of `none`, `no_other_account`, `another_account`) and `POST /api/v1/auth/external-auth/link/decline`. The mail step's link carries its secret in the URL fragment (`#token=…&pending=…`). The external sign-in's cookies are set and cleared by AsterForge (`__Host-` over HTTPS).
  - The external sign-in steps a page starts (`POST /api/v1/auth/external-auth/{kind}/{provider}/start`, `email-verification/start`, `email-verification/confirm` and `link/decline`) require a request from a page of this site: a request whose `Origin`, `Referer` or `Sec-Fetch-Site` does not name a trusted source, or that names none, answers `403 forbidden`. Browsers send these headers on their own; a non-browser client that calls these steps directly receives `403`.
- **Panel sessions are AsterForge's browser sessions** — Clients and operators must adapt:
  - `POST /api/v1/auth/refresh` reads only the refresh cookie; a `refresh_token` in the request body is no longer accepted.
  - The session cookies are named `ygg-access`, `ygg-refresh` and `ygg-csrf`, with the `__Host-` prefix over HTTPS; `GET /api/v1/public/frontend-config` gains `csrf_cookie_name`, the CSRF cookie the panel reads. Everyone signs in again after the upgrade.
  - The `auth_cookie_secure` setting and `[auth].bootstrap_insecure_cookies` are removed: each request's scheme decides the cookie attributes.
  - A new password is 8 to 128 printable ASCII characters; existing passwords keep signing in.
  - During a due access review, sign-in answers `409 auth.access_review_pending`, and the launcher's `authenticate` answers `ForbiddenOperationException` with the same reason.
  - The `auth-session-cleanup`, `yggdrasil-token-cleanup` and `contact-verification-token-cleanup` tasks are gone: AsterForge's `com.astercosm.forge.auth.upkeep` removes ended sessions, launcher tokens and expired links on the maintenance interval.
  - `auth_register_activation_ttl_secs` applies to the next registration without a restart.

- **Maintenance settings follow AsterForge's upkeep** — Audit log and mail outbox cleanup run as AsterForge's upkeep tasks on the maintenance interval; the product's own audit cleanup task is gone. The irreversible migration `m20261210_000006_legacy_maintenance_settings` keeps what earlier releases ran for stored values and logs each value it changes or adds at INFO.
  - `audit_log_retention_days`: `0` now keeps audit records forever, and negative or non-integer values are refused when written. Earlier releases ran 90 days for a stored `0`, negative, non-integer or unreadable value, so the upgrade stores `90` for those; positive values are kept (at most 36,500).
  - `maintenance_cleanup_interval_secs` accepts 60 to 86,400 seconds. The upgrade clamps a stored value into that range (below 60 becomes 60, above 86,400 becomes 86,400) and stores `3600`, the interval earlier releases ran, for a zero, negative, non-integer or unreadable value. Values outside the range are refused when written.
  - New setting `mail_outbox_retention_days` (`0` keeps forever): delivered, failed or superseded mail outbox rows older than this many days are removed. Existing sites keep every outbox row, as before: the upgrade stores `0` for them. To start cleaning up, set it to a number of days. New installations start with 30 days.
  - Admin overview: the system health comes from the scheduled checks' last runs. `system_health.components` holds one entry per check (`system_health_check`, `yggdrasil_storage_consistency`); `system_health.task_id` and the components' `details` are removed.

- **Background tasks run on AsterForge's task queue** — Yggdrasil's own task table and dispatcher are gone; texture previews run as a task kind on AsterForge's queue, under the same name and with the same three attempts. The irreversible migration `m20261210_000007_import_background_tasks` moves every task into AsterForge's table, keeping ids, statuses, attempts, results and times, and drops `background_tasks`. The scheduled maintenance run history (`system_runtime` tasks) is not moved; the scheduled tasks' own run status replaces it. Stop every instance before upgrading.
  - `task_retention_hours` becomes `task_retention_days` (`0` keeps finished tasks forever). The upgrade rounds a stored value up to whole days (`ceil(hours / 24)`, so 1 to 24 hours become 1 day and 25 become 2), and stores 1 day, the 24 hours earlier releases ran, for a zero, negative, non-integer or unreadable value. Without a stored value the default is 1 day. Each converted value is logged at INFO.
  - `background_task_max_attempts` is removed: each task kind sets its own attempts. Startup deletes the stored key.
  - Admin task API: the list is ordered newest first and pages by `after_id` alone (`after_updated_at` is removed); each item carries `entry`: `"task"` with the task's fields, or `"undecodable"` with only its `id` for a stored task this version cannot read. Status `canceling` is new. `expires_at` is removed. The `system_runtime` kind, its payload and result, and its presentation codes are removed. New `POST /api/v1/admin/tasks/{id}/cancel` requests the cancellation of a queued or running task (audit action `task_cancel`).

- **Site split into a landing page and an `/app` app; old panel URLs no longer work** — The player and admin panel now lives under `/app/*`; every other path belongs to the landing side, which by default is the existing public entry page served at `/`. Routing is decided by the first path segment only: unknown `/app/*` routes return to `/app`; on the landing side, unmatched extensionless paths return to `/` in the default `builtin` mode (missing files such as `/missing.png` answer 404, and API and health paths are never part of the landing side), while `landing_mode = "disabled"` sends them to `/app`. Old panel URLs have no compatibility redirects to their new addresses, so bookmarks and links to `/account`, `/account/*`, `/admin/*`, `/login`, `/settings/security` and the like land on `/` (or `/app` when the landing page is disabled); their new homes are the same paths under `/app` (`/app/account`, `/app/admin/*`, `/app/login`, `/app/settings/security`, and so on); `/` itself still shows the public entry page. The public texture library stays where earlier releases published it, at `/textures` and `/textures/{id}`, now on the landing side: the default `builtin` landing serves it, and with another landing mode those paths belong to that landing (a custom landing page builds its library on the public texture library API). Links the server generates (password reset and invitation emails, contact verification, external-login returns and errors, Yggdrasil `meta.links.register`) now point at `/app/...`. Reset and invitation emails sent before upgrading still contain the old paths; request a new email after upgrading. API and Yggdrasil protocol URLs are unchanged (the external-login callback moves to one URL for every provider, see above), and `/` keeps answering `X-Authlib-Injector-API-Location` (now also for `HEAD`). The service worker that older releases registered at `/` is retired automatically by a self-unregistering `/sw.js`.

- **Texture schema and review addressing** — The consolidated, irreversible `m20261129_000001_texture_assets_and_blobs` migration moves object metadata into `minecraft_texture_blobs`, collection membership into `wardrobe_items`, and moderation history into `texture_library_rounds`, removing the absorbed texture columns. Startup upgrades retain the existing Forge migration lock; SQLite upgrades use a single writer connection, validate foreign keys before commit, and restore the original enforcement mode on success or failure. Back up the database and object store before upgrading; rollback requires restoring that backup. Review endpoints now address `/admin/texture-library/rounds/{round_id}/approve|reject|unpublish`; rebuild the panel and update clients. New uploads use immutable `{shard}/{hash}/{generation}.png` object keys; existing object keys remain readable.

- **Login and wardrobe API responses** — Clients must handle these status changes:
  - `POST /api/v1/auth/login`: a disabled or pending-activation account answers `401 auth.credentials_failed`, like an unknown account; there are no distinct codes for them (see the AsterForge beta.1 entry above).
  - `POST /api/v1/auth/login` and Yggdrasil `POST /authserver/authenticate` can now return `429` with a `Retry-After` header while an identifier is in login failure backoff (`rate_limited` envelope on the web API, `TooManyRequestsException` on Yggdrasil).
  - Changing a wardrobe texture's model onto a texture/model combination the owner already collects returns `400 wardrobe.texture_duplicate`. (#91, #96)

- **Per-IP limit on credential and auth-flow endpoints** — The `rate_limit.auth` tier (burst 5, then one request per 2s per client IP by default) now actually guards web login, setup, registration and its resend, contact verification, password reset and change, invitations, email change and its resend, passkey login, the external-auth flow endpoints, and Yggdrasil `authenticate` and `signout`; it previously applied to no route. Over the limit these return `429` with `Retry-After` (`rate_limited` envelope on the web API, `TooManyRequestsException` on Yggdrasil). Yggdrasil `refresh`, `validate` and `invalidate` stay exempt, so launchers (HMCL, PCL) refreshing and validating tokens are never limited; the site session refresh is off this tier and carries the looser `api` tier (#122). The client IP honors `X-Forwarded-For` only from `network_trust.trusted_proxies`; deployments behind a reverse proxy must list it there, or every player shares the proxy's bucket. The limit runs before the captcha and the login failure backoff and follows `rate_limit.enabled`. Limiter state is now shared by all HTTP workers. A `[rate_limit.*]` section that sets only one field now keeps that tier's default for the other (previously a missing `burst_size` became 60 and a missing `seconds_per_request` became 1 for every tier). Players behind one shared address (NAT, school, LAN event) share a bucket; raise `rate_limit.auth.burst_size` for such sites. (#119)

- **Login backoff counts per identifier and client source** — Login backoff now counts per submitted identifier and client source (IPv6 /64), so failures from one source no longer delay sign-ins from others. Every password attempt (panel sign-in, Yggdrasil `authenticate` and `signout`) also takes from one bucket per identifier across sources, at the `rate_limit.auth` tier; Yggdrasil's own per-username buckets for `authenticate` and `signout` are gone (they now share the identifier's budget). The per-IP `rate_limit.auth` tier and the web login captcha are unchanged.

- **Per-IP `public` and `api` tiers are applied** — `rate_limit.public` (burst 30, then one request per second by default) now guards anonymous site reads: texture library browsing (`texture-library/tags`, `/textures`, `/textures/{id}`), `public/frontend-config`, `auth/check`, the captcha policy and challenge, and external-auth provider discovery. `rate_limit.api` (burst 120, then one per second) now guards the session-authenticated site API: account, permissions, Minecraft profiles, wardrobe, library copy and report, `auth/me`, `auth/refresh`, `auth/logout`, profile and avatar, sessions, passkey management and external-auth links; the Yggdrasil texture upload/delete API (`PUT`/`DELETE /api/user/profile/{uuid}/{type}`) uses the same thresholds in its own bucket with `TooManyRequestsException`. Both tiers previously applied to no route. Each tier is one bucket per client IP shared by its routes and independent of the other tiers; every route carries at most one tier, and the limit runs before authentication. Over the limit these return `429` with `Retry-After`. Launcher and game-server traffic (metadata, `join`/`hasJoined`, profile and name lookups, `minecraftservices`, token refresh/validate/invalidate, texture bytes) and generated texture previews carry no tier, so a game server resolving many players from one address is never limited. Sites with many users behind one address should raise these tiers' `burst_size`. (#122)

- **The `[texture_storage]` config section is refused** — A `config.toml` that still names the pre-v0.1.0-alpha.6 `[texture_storage]` section is refused at startup as an unknown field; rename the section to `[object_storage]`. The rename and its migration steps were announced in v0.1.0-alpha.6, and the compatibility alias has since carried the v0.1.0-beta.1 and v0.1.0-beta.2 upgrade windows. (#170)

- **Legacy external-auth request aliases are removed** — The admin provider API no longer accepts the `authorize_url` alias of `authorization_url` (provider create, update and test-params) or the `kind` alias of `provider_kind` (provider test-params): create and update answer `400` for them as unknown fields, and test-params ignores them. Send `authorization_url` and `provider_kind`; the admin panel already does. The external sign-in start body (`POST /api/v1/auth/external-auth/{kind}/{provider}/start`) no longer carries the never-read `redirect_uri` field — the callback redirect target is derived server-side from the public site URL, and a stale page that still sends `redirect_uri` is unaffected because unknown request fields are ignored. (#170)

- **Startup repairs stored data only earlier releases wrote** — The first boot on this release rewrites two shapes no current release writes. A `branding_description` that still holds one of the service template's placeholder texts ("Reusable Aster service foundation" and its variants) is rewritten to the current default, so a site that never customized its description stops showing the template's demo text; a customized description never matches. A Microsoft external sign-in provider written before the per-kind options existed has its tenant, embedded in the stored `issuer_url`, backfilled into `options.microsoft.tenant` with the URL column cleared — the shape the admin form saves today; sign-ins worked either way. A row the repair cannot parse is left untouched with a warning (an administrator repairs it by saving the provider), and the repair is idempotent. (#170)

- **Audit enums are declared through Forge's `str_enum!`** — `AuditAction` and `AuditEntityType` switch from the local `define_audit_wire_enum!` macro to AsterForge's `str_enum!`, keeping one string-enum API across the organization. The wire contract is unchanged: every stored string, `Display` form and serialized JSON value is byte-for-byte the same, pinned by a golden fixture over all 89 actions. `AuditAction::COUNT`, `AuditAction::index()` and `AuditAction::from_str_name()` (and the `AuditEntityType` equivalents) are removed — use `ALL.len()`, a position lookup over `ALL`, and `FromStr`. (#193)

### Changed

- **Captcha images are drawn by the new `captcha-rs` 1.x engine** — Visual captcha challenges render with the rewritten captcha-rs 1.x engine (a multi-font pool and new interference and wave effects), so challenge images look different. The API contract is unchanged: `challenge_id`, the `data:image/jpeg;base64,` image payload, `mime`, `expires_in`, the character set and the answer hashing stay as they were, and the per-preset knobs (height, complexity, distortion, interference lines/ellipses, JPEG quality) keep their meaning under the new engine. No compatible 0.x release exists upstream; 1.x is a rewrite, not an evolution.

- **Launcher tokens end with the account's sessions** — The site's "sign out other sessions" (`DELETE /api/v1/auth/sessions/others`) ends every launcher session of the account, in the same transaction: launchers sign in again. The answer's `removed` and the audit entry count both (the entry's `launcher_removed` says how many were launchers'). A server's `hasJoined` answers a launcher's `join` only while the launcher session that made it is live and its account may sign in and is not barred from Yggdrasil access. An account that must change its password is told so by the launcher's `authenticate`: `403 ForbiddenOperationException` with "Change your password on the website before signing in to the launcher." instead of the invalid-credentials message.

- **Launcher sign-ins have their own rate limit tier** — Yggdrasil `authenticate` and `signout` now read the new `[rate_limit.yggdrasil_auth]` tier (burst 20, then one request per second per client IP by default) instead of borrowing `rate_limit.auth` (burst 5, then one per 2s). Players behind one address add accounts in their launchers together, which the site's tighter tier refused. The site sign-in keeps `rate_limit.auth`, and so does the per-username attempt bucket every password attempt draws from. A `config.toml` without the new section takes its defaults.

- **Sign-in rate limits during a Redis outage** — While the shared Redis store is unavailable, the sign-in rate limits (panel credential endpoints, Yggdrasil `authenticate` and `signout`, per address and per username) continue per instance instead of refusing requests. With one instance nothing changes; with several, each instance applies the limit on its own until Redis is back.

- **Explicit texture lifecycles** — Logical assets share reference-counted physical blobs; upload reservation, publication, and retryable cleanup are separate states, so a delayed cleanup cannot delete a re-uploaded generation. Asset deletion removes dependent records transactionally and invalidates cached projections even when commit confirmation is lost. Review dialogs retain the opened round identity, and reports target the publication that was actually reported rather than a later resubmission. Historical duplicate assets, profile bindings, labels, and moderation records survive migration. Offline database migration copies the new product tables in dependency order while retaining its exclusive target session.

- **Self-validating texture blob lookup** — A hit in the shared hash → blob lookup cache is now confirmed against the database (one indexed query) before it is served; a stale entry is dropped and refilled. A lost or racing invalidation now costs one extra read: a lookup that starts after a deletion commits no longer resolves to the deleted texture or a retired blob generation on any node sharing the cache (requests already validated before the commit may still complete). The content-addressed byte LRU is unchanged. AsterDrive's event-bus invalidation was evaluated and not adopted: `CommitEffects` already centralizes invalidation per transaction outcome (see `developer-docs/en/architecture/caching.md`). (#89)

- **Wardrobe entries are unique per owner and texture fingerprint** — Migration `m20261130_000001_wardrobe_item_fingerprints` adds `wardrobe_items.fingerprint` (`{type}:{model}:{hash}`) with a unique `(user_id, fingerprint)` index on SQLite, PostgreSQL, and MySQL. Existing duplicates are grandfathered, not merged: the entry with the lowest texture id keeps the fingerprint and the others keep working with a NULL fingerprint. The legacy-binding registration sweep now converts or rebinds under the owner lock through an insert-or-find-winner upsert, so scan order and concurrent uploads can no longer create a second entry, and an existing entry's display name is never overwritten. Changing a wardrobe texture's model onto one the owner already collects returns `400 wardrobe.texture_duplicate`. The migration is reversible. (#91)

- **Per-account login failure backoff** — Web login and Yggdrasil `authenticate` now back off per submitted identifier and client source (see Breaking Changes): from the third failure within 15 minutes, attempts are refused for 2s, doubling up to 60s, with `429` + `Retry-After` in each API's existing rate-limit shape. Unknown identifiers are counted exactly like wrong passwords; a correct password clears the count even when the account policy then rejects it (disabled, pending, banned); the captcha is checked before the backoff, blocked attempts neither count nor extend the block, and a successful login resets it. Yggdrasil `authenticate` now verifies the password before account state, so unknown, disabled, pending, and banned accounts take the same time to reject. Follows `rate_limit.enabled`; needs the memory or Redis cache. (#96)

- **Operator CLI builds** — Default builds, release binaries, and published images include `operations-cli`. A build with `--no-default-features --features server` keeps `serve`, `version`, and piped `hash-password` input. Masked terminal input requires `operations-cli`. (#70)

- **Mails greet recipients by their profile display name** — Greeting mails (register activation, contact change confirmation, password reset and its notice, contact change notice, login email code, sign-in method added) carried the username even when the account had a profile display name, and so did the envelope's To name. They now carry a `display_name` payload field and greet by it; the To name follows the same resolution: the profile's display name when set and not blank, else the username. `{{username}}` stays available to custom templates, stored rows from before the field existed decode with the default and greet by the username, HTML greetings escape the name, and the admin template catalog documents the new variable (en and zh). (#131)

- **Documentation site runs on Astro Starlight** — The user and deployment docs and the developer docs build as two Astro Starlight sites, merged under one static artifact (`/` and `/developer`), with directory routes, normalized internal links, a stabilized shell across soft navigation, and both sites built in CI. (#171)

- **Oversized test files split into per-domain submodules** — The 3725-line database migration CLI test binary becomes a thin root file with per-group modules (apply and resume, cross-backend, preflight and endpoints, index verification, foreign keys, value fidelity), and the shared test state assembly, rate-limit/cache helpers and clock move into dedicated submodules to keep every file under the 1000-line limit. Pure moves: the test list and the nextest overrides are unchanged. (#166, #184)

- **Dependency upgrades** — `sysinfo` aligns with Forge at 0.40 (the lockfile previously carried 0.39.6 beside the 0.40.4 the Forge metrics pin pulled), the protocol crate moves from `http` 0.2 to 1.6 (actix-web 4.24 requires a concrete status code at the protocol boundary), and the frontend panel bumps 18 direct dependencies within their majors (React 19.3, Vite 8.4, TypeScript 7.1, Tailwind 4.3, Vitest 5.1 lines; `@base-ui/react` and `msw` stay one release behind their 24-hour supply-chain cooldown). The captcha-rs 1.1 and rsa 0.10 upgrades have their own entries. (#229, #231, #233)

### Fixed

- **Player names are unique ignoring letter case on every database** — A new profile or a rename whose name differs from another profile's only in letter case is refused (`minecraft_profile.name_taken`). Profiles carry Forge's name key in a unique index, and every lookup by name (Yggdrasil profile-name sign-in, the profile lookup by names, the admin name filter) ignores ASCII letter case and returns the stored spelling. `database-migrate` copies the key. (#174)

- **Refused admin texture deletions answer `403`** — When an admin texture deletion (a profile texture, textures by hash, or a texture library texture) is refused, the route now answers `403` instead of `500`.

- **A pending email change no longer follows a moved address** — A pending email change is tied to the account's confirmed address at the moment of the request. When an administrator moves the address (`PATCH /api/v1/admin/users/{id}` with `email`) while a change is pending, the pending change is dropped and its mailed link stops working: confirming it answers `400 auth.link_not_valid`, resending answers `404 auth.email_change_not_pending` and mails nothing, and the account keeps the administrator's address. The user signs in again and starts a new change. (#138)

- **A wardrobe fingerprint rewrite takes the owner lock** — `update_wardrobe_metadata_for_user` rewrote an entry's fingerprint while holding only the asset row lock, so a concurrent collection of another asset of the same owner could meet the rewrite at the `(user_id, fingerprint)` unique index instead of serializing on the owner's profile row the way every other owner-level wardrobe write does; the index kept the rows distinct but aged the collection's stamp behind the uncommitted rewrite. The owner lock now precedes the asset row lock, in the order uploads, bound-asset collection and library copies already use, and a purged owner reports the asset as absent. (#191)

- **A late `/auth/me` answer can no longer overwrite a switched session** — `refreshUser()` captures the session generation before reading `/auth/me` and drops the answer when the session changed in flight, the same guard the post-refresh identity re-check already uses; a response that arrives after the panel switched account no longer overwrites the new session's state. The texture library pagination test also waits for the second page's rows to render before asserting, instead of racing the whole-tree role lookup. (#177, #179)

### Security

- **Server errors answer with their class text** — The response body carried each error's own message for every status, including the 5xx classes whose message is internal diagnostic text. The error layer now classifies each variant once, exhaustively: server failures (database, configuration, internal) log at error level and answer with their class's fixed text, while expected failures — the client-facing 4xx messages, the mail transport's redacted display, the background task's fixed text — log at warn and keep their message. The classification is a match without a wildcard, so a new variant states its level and text at compile time. (#149, #219)

- **`rsa` upgraded to the stable 0.10 line** — The release candidate moves to rsa 0.10.0 (accepted again by crypto-glue 0.2.3 through webauthn-rs 0.6.3), which patches RUSTSEC-2023-0071; the deprecated `RsaPrivateKey`/`RsaPublicKey` aliases become `PrivateKey`/`PublicKey` and the `deny.toml` ignore is dropped.

## [v0.1.0-beta.2] - 2026-11-28

### Release Highlights

**beta.2 is an engineering-quality release.** The frontend panel is structurally aligned with the AsterDrive paradigm — shared data layer, feature directories and quality gates — while the backend gains process role separation and a formal CLI. No protocol or schema changes.

- **Frontend structure migration aligned with AsterDrive** — unified data-acquisition layer, 9 oversized pages split into feature directories, dead code and dead dependencies purged (#52-#59)
- **authlib-injector protocol e2e suite** — authserver / metadata / profile / textures covered by a dedicated Playwright project (22 cases), plus 29 UI cases across 5 core-flow specs
- **UI guidelines with a react-doctor gate** — the skin-station/admin-app paradigm is written down and enforced by `doctor.config.ts`
- **i18n consolidation with a parity gate** — dead label tables removed, plural-aware keys, en/zh key-parity test and a duplicate-key merge guard
- **Backend serve role separation and CLI** — `serve [all|api|worker]`, clap 4 with `hash-password` and `--config-file` / `--data-dir`, and texture preview rendering moved off the request path

### Added

- **Formal clap 4 CLI** — `aster_yggdrasil` now uses a clap 4 command-line framework; invoking it without a subcommand behaves exactly like the historical single-process start. New `hash-password` subcommand: interactive input goes through an inquire masked prompt with retry on invalid input, piped input is read to EOF (`take(4099)` reads one extra byte so a truncated secret is rejected instead of silently accepted) and stripped of CRLF; stdout carries only the Argon2id PHC string and never touches configuration, logs or server resources. Secrets are held in `secrecy::SecretString`, and Argon2 runs on a dedicated `PasswordHashRuntime` instance that does not share the login worker pool.

- **serve role process separation** — `aster_yggdrasil serve [all|api|worker]` (default `all`, fully backwards compatible) trims each process to its role. The `api` role serves HTTP only while background tasks stay queued for a worker; the `worker` role consumes background tasks and mounts only the health probes (`/health` and `/health/ready` for orchestrators, with `RoleHealth` judging ready/live from initialization flags, task-consumer running state and the shutdown signal). Process-level maintenance (system metric sampling, runtime config hot-reload subscription) keeps running in every role, and the shutdown dependency graph is trimmed per role (mail drain and database close only wait on `task_consumers` in consuming roles).

- **CLI `--config-file` / `--data-dir`** — global flags (mutually exclusive, also available as the `ASTER_CLI_CONFIG_FILE` / `ASTER_CLI_DATA_DIR` environment variables). Config parsing, default config generation, relative path anchoring and the crash log directory all follow the instance location resolved by the CLI; with no flags, behavior is identical to the past (`data/config.toml` under the working directory).

- **Basic auth for the Prometheus scrape endpoint** — new `[observability.prometheus.basic_auth]` (`enabled` / `username` / `password_hash`). The password is stored as an Argon2id PHC verification string and checked against an instance-independent Argon2 runtime (default concurrency 2); once the budget is exhausted, requests are rejected immediately without competing with login verification for working memory. Failures return `401` with `WWW-Authenticate: Basic`, `Cache-Control: no-store` and an empty body; successful responses are equally no-store.

- **Configurable Argon2 concurrency** — new `[auth] password_hash_max_concurrency`, default `2` (from `aster_forge_auth::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY`). Each Argon2 task occupies roughly 64 MiB of working memory, so the default worst-case concurrent footprint is about 128 MiB. Changing it requires a restart.

- **Audit shutdown recovery** — on process shutdown the audit writer completes a final drain; records that remain unacknowledged are written by Forge into the private recovery directory `data/audit-recovery/audit-{uuid}.json` (0600 files, 0700 directory), and shutdown ends with an error reporting the path for manual ops reconciliation. The system never replays these records automatically.

- **Unified frontend data-acquisition layer** — `useCursorList` (semantic cursor stack, generation race guard, single request path via anchor-signature reset, row-level `setItems`/`reloadFirstPage`), schema-driven `useManagedListQueryState` (URL params preserved, invalid params normalized, legacy offset params removed), `useDebouncedValue`, ref-latched `usePendingAction`/`usePendingId`, generic `useConfirmDialog` and a `ttlPromiseCache` primitive. 18 hand-rolled cursor/debounce/URL-sync sites migrated onto the skeleton; error normalization collapsed to one implementation (transport error kind in `http.ts`, message chain in `useApiError`); texture tag cache ownership moved from `yggdrasilService` into `textureTagStore`, leaving the service layer as pure adapters. (#57)

- **Frontend UI guidelines and react-doctor gate** — `frontend-uiux-guidelines.md` codifies the binary paradigm (skin-station user area vs admin app area), entry/dialog taxonomies, motion budget and a state checklist; `doctor.config.ts` enforces it through react-doctor with per-file reasoned exemptions. Guideline violations fixed along the way: `dark:bg-[...]` theme swaps replaced with dual-layer opacity crossfades, public-area colors tokenized via `--public-*` / `--shell-sidebar` tokens, `TextureTagFilterPopover` rebuilt on Base UI (focus trap, aria attributes), dialog Close aria-label localized, region spinners moved to Skeleton. (#54)

- **Frontend test infrastructure** — new `src/test/` support: typed fixtures (API response envelope + entity factories), interpolated mock `t`, deferred promises, auth state seeding, and an MSW server that errors on unhandled frames; `msw` and `@testing-library/user-event` added. The 1577-line `App.test.tsx` is split into colocated test files (all 601 baseline tests kept) and the worst-offender admin/audit tests migrate onto typed fixtures — 668 unit tests total. The mock-vs-network boundary is documented in `src/test/README.md`. (#53)

- **E2E suites** — shared `e2e/support/` layer (API seeding, page auth flows, env-based credentials) and a setup project persisting storageStates for parallel workers. Five UI specs cover auth (9), account (5), admin (4), guards (6) and smoke (5) — 29 cases green. The authlib-injector protocol suite runs on its own Playwright config and port: authserver (6), metadata (2), profile (7), textures (7) — 22 cases green, driven through the request context. (#56)

- **Admin forms onto zod and shared interaction components** — `RefreshButton`/`LoadingButton` in `components/common` replace all 21 spinner-toggle refresh buttons, with the three refresh icon names unified into one `Refresh` entry in the icon registry; `useClipboard` collapses 6 hand-written clipboard call sites; the dialog lifecycle (DialogPhase state machine, exit-complete signals, jsdom-safe motion) is ported from AsterDrive with its full test suite. `validation.ts` gains `inviteUserSchema`/`banFormSchema`, dropping two duplicated `isValidEmail` copies while messages stay key-in-schema for l10n reactivity. (#58)

### Changed

- **Texture previews generated as background tasks (AsterDrive thumbnail paradigm)** — a cache miss on `GET /api/v1/texture-previews/{hash}/{file_name}` no longer renders synchronously in the request path (previously a ~76 ms `spawn_blocking` 3D render inside the api process); the endpoint enqueues an idempotent `texture_preview_generate` background task and returns `202 Accepted + Retry-After: 2`. The worker's dispatch lane renders and writes the result back to object storage, after which the next request returns a 200 immutable PNG. Enqueueing deduplicates against active tasks (only waking the dispatcher), failed tasks are no longer rebuilt by request traffic (the endpoint turns 404, preventing retry storms), and concurrent first requests are covered by the dedupe key. The api process does zero rendering, so `serve api` / worker separation now covers the rendering surface too. The render target (hash + skin model) is decoupled from render parameters (the current runtime config spec); parameter adjustments take effect naturally with the next task.

- **Removed actix per-request access log** — the HTTP middleware chain drops `middleware::Logger::default()` (same as AsterDrive); request observability is carried by Prometheus metrics and request ids. The middleware previously emitted one INFO line containing source paths for every frontend static asset request, producing heavy noise under service worker precaching.

- **Observability config onto the Forge shared validation pipeline** — the static config now uses Forge `aster_forge_metrics::ObservabilityConfig` (deleting the locally copied defaults, redacted Debug, OTLP mapping and provider assembly); the root config derives `aster_forge_config::ValidateConfig` and loads through `aster_forge_config::load_config` (section validation + cross-section deployment rules in one pass; config sections without a compiled exporter are zeroed at deserialization). Metrics identity is provided via `MetricsIdentity`, `service_instance_id` comes from the config-sync runtime id, and the `com.astercosm.yggdrasil` profile namespace and `astercosm-metrics/v1` schema token are unified through Forge constants.

- **Argon2 default concurrency lowered from 8 to 2** — deployments that do not set `password_hash_max_concurrency` explicitly drop their worst-case concurrent Argon2 working memory from ~512 MiB to ~128 MiB per process after upgrading. Configure it explicitly if you need higher concurrency.

- **Forge #90 batch upgrade** — all `aster_forge_*` dependencies upgraded to the published crates.io batch (audit/auth/cache/config/crypto/db/db_migration/external_auth/http/logging/mail/metrics/middleware/observability/panic/runtime/tasks/test/utils). The panic hook's crash-log ancestor directory is now created explicitly by bootstrap (`data/`); Linux keeps the private crash log behavior, while on platforms where Forge private-file mechanics are not yet supported (macOS etc.) startup degrades to unavailable with a warning (fail closed), leaving normal service unaffected.

- **GPL rate-limiting dependency replaced** — `actix-governor` (GPL-3.0-or-later) removed; admin IP rate limiting now uses the GPL-free Actix middleware from Forge `aster_forge_middleware` 0.1.0-alpha.6 (wrapping the MIT OR Apache-2.0 `governor` crate). The 429 response envelope, burst/period semantics, trusted-proxy client IP bucketing and cross-worker shared quota behavior are unchanged. `cargo deny check` licenses passes again without exceptions.

- **Frontend toolchain migrated to TypeScript 7 GA** — `@typescript/native-preview` (tsgo) is replaced by `typescript` 7.0.2, with `build`/`check` running `tsc`. `generate-api` depends on openapi-typescript's TS JS API and now uses `bunx` to temporarily inject `@typescript/typescript6` 6.0.2 for generation while the project itself stays on TS7 (following the AsterDrive pattern). Adapted to react-i18next 18 `TFunction` types, jsdom 31 `getComputedStyle` behavior and biome schema 2.6.8; frontend dependencies fully refreshed (vitest 5, jsdom 31, vite-plugin-pwa 2, i18next 27, react-i18next 18, etc.).

- **Frontend feature-directory migration** — 9 oversized pages split following the admin-users-page pattern (page shell + controller + private components + colocated tests), zero behavior change: AdminSettingsPage 2444 → 13 files (shell 177; draft engine wired to settingsNumberDraftSchema; save-bar/setting-row DOM preserved), TextureWardrobePage 1579 → 11 files (shell 266; 22+ states grouped into the controller by responsibility), AdminTextureLibraryTexturesPage 1445 → 8 files (shell 373), AdminExternalAuthPage and its 887-line provider dialog → 8 files (dialog now rides DialogLifecycle; +5 tests for the previously untested page), AccountSettingsPage 1096 → 6 files (shell 128), MinecraftProfilesPage 1063 → 6 files (shell 33; tests split by domain), LoginPage 899 → login-page/ plus a new RegisterPage (registration is its own route-rendered page; login keeps recovery only), AdminYggdrasilForwardingPage 949 → 6 files (shell 201), PublicTextureLibraryPage 770 → 8 files (shell 274). Page shells stay ≤ 373 lines, no file exceeds 800, page-private components remain inside their page directory, and e2e selectors (settings-save-bar, auth form labels, wardrobe flows) are preserved. (#59)

- **i18n consolidation with parity gate** — the hardcoded 546-line English presentation label table is deleted (pages already consume the t-aware `tasks.ts`/`audit.ts`); broken `t("cancel")` keys fixed to `common.cancel`; duration units rendered through plural-aware `time.json` keys; `document.documentElement.lang` synced with the active locale. The resources merge now guards against duplicate keys (throws with the key path and file names involved) and the silently-shadowed personalSettings subtree is dropped. Six dead en `_plural` keys fixed to `_one`/`_other` (counts other than 1 previously rendered singular). `keyParity.test.ts` (9 cases) enforces that stripped-plural key sets match between en and zh, with real regressions covering cancel/duration/plurals. (#55)

- **Dead code and dependencies purged** — zero-consumer hooks (`useApiList`, `useAsyncTask`) and `AdminLayout` removed; router alias files deleted with `App.test.tsx` importing the guards directly; `react-devicons` and `xml-formatter` dropped along with their vite chunk/inline/precache branches; unused data-theme color presets removed from `index.css`. shadcn stays: its CSS export is the Tailwind 4 theme base (imported by `index.css`). (#52)

### Fixed

- **Frontend race and dialog-lifecycle hardening** — review rounds across the migration: profile texture loads guarded by a generation counter so stale responses can no longer overwrite the selected profile's textures or loading flag; admin keyword drafts no longer overwrite restored URL filters (URL stays authoritative until the user edits; resets adopt URL state); settings labels associated with their controls (`htmlFor` / `fieldset` + `aria-labelledby`), enum toggle buttons expose `aria-pressed`, the display unit is pinned after a successful conversion, and signature-key rotation is gated while unsaved drafts exist (with a bilingual dirty hint); texture library detail loads are numbered so a slow response for texture A cannot replace texture B's detail or loading state; `usePendingAction`/`usePendingId` use operation tokens so a cleared action's `finally` can never release the lock belonging to a newer action; external-auth saves carry their dialog session so late completions cannot close a newer dialog or wipe its drafts; settings save switched to `Promise.allSettled` (partial success commits fulfilled configs without resubmission and keeps failed drafts); reviews-mode enum filters accept `__all__` so user-selected values survive URL round-trips; wardrobe edit save is session-scoped end to end (late metadata completions only affect their own session; a failing tag write keeps the dialog open with the draft intact and retries only the tag write; skip-reuse compares the request payload); forwarding form updates send only fields changed from the edit-session baseline; `useCursorList` reloads instead of short-circuiting when disabled mid-flight. (#64)

### Security

- **Timing enumeration fix for unknown-account login** — virtual Argon2 verification for unknown identifiers now uses the same wait semantics as existing accounts (`verify_password`). It previously used the non-blocking `try_verify_password`, which returns immediately when the permit pool is saturated, letting an attacker saturate it with concurrent requests and distinguish account existence from response timing. The lowered default concurrency makes the trigger threshold easier to reach.

- **Frontend dependency supply-chain hardening** — fixed the `brace-expansion` (5.0.11), `fast-uri` (3.1.7) and `ip-address` (10.7.6) transitive dependency vulnerabilities; `bun audit --audit-level=high` is back to zero. New `frontend-panel/bunfig.toml` sets a 1-day release cooldown (`minimumReleaseAge = "1d"`): `bun install`/`bun update` no longer auto-resolves versions published less than 24 hours ago, with per-package exemption via `bun update --minimum-release-age=0 <pkg>` for emergencies.

## [v0.1.0-beta.1] - 2026-06-20

### Release Highlights

**AsterYggdrasil enters the beta stage!** After 6 alpha iterations the core functionality (full Yggdrasil protocol, skin station, multiple login methods, texture library review workflow, fine-grained operator management) has stabilized; this release moves to the beta channel, focusing on operational governance and extensibility.

- **User capability bans** — administrators can precisely ban specific user capabilities per scope (Yggdrasil authentication / joining servers / profile management / texture upload / texture library interaction), permanent or time-limited, with public reasons, revocation and append-only event auditing, without disabling the whole account
- **Yggdrasil upstream session forwarding** — `hasJoined` verification can orchestrate local and remote (including genuine Mojang) Yggdrasil-compatible session servers, probing by priority/weight with optional upstream texture proxying, supporting hybrid authentication architectures
- **System-wide cursor pagination** — all list endpoints migrate from offset to cursor pagination, significantly improving performance under large datasets (composite indexes + fixed ordering)
- **External authentication enhancements** — email supplemental verification, password binding, auto-provisioning/linking, email domain allowlists, Microsoft tenant, OIDC claim mapping; third-party login becomes more flexible and controllable

### Breaking Changes

- **List endpoints unified onto cursor pagination**: audit logs, background tasks, users, profiles, textures, sessions, passkeys, invitations and other list endpoints migrate from offset pagination (`{ items, limit, offset, total }`) to cursor pagination. Cursors are based on the composite key `(created_at, id)` (some tables `(updated_at, id)`); responses gain `next_cursor` / `has_more` fields; query parameters drop `sort_by` / `sort_order` in favor of a fixed `created_at DESC, id DESC` ordering, with pagination driven by `limit` + `after_created_at` / `after_id` (or a string cursor). Migration `m20260619_000001_cursor_pagination_indexes` adds composite indexes to the affected tables to support cursor queries. Third-party scripts and custom clients calling list endpoints with the old offset / sort parameters must adapt to the new response shape and query parameters.

### Added

- **User capability bans**: administrators can issue fine-grained capability bans against users, precisely blocking specific operations per scope without disabling the whole account. There are 5 ban scopes: `yggdrasil_access` (Yggdrasil authentication / token validate), `yggdrasil_join` (session join / hasJoined), `minecraft_profile_manage` (profile rename), `texture_upload` (skin / cape upload), `texture_library_interact` (public library copy / submit / report). Ban status `UserBanStatus`: `active` / `revoked` / `expired`; responses additionally provide `effective_status` (`active` but past `expires_at` returns `expired`) and an `effective` boolean. Bans support a time window `starts_at` / `expires_at` (empty `expires_at` means permanent), `reason` (required, ≤128 chars), `public_reason` / `admin_note` (optional, ≤1000 chars) and `revoke_note`. Admin APIs: `GET /api/v1/admin/user-bans` (cursor pagination, filterable by `user_id` / `scope` / `status` / `effective_only`), `GET /api/v1/admin/user-bans/{ban_id}`, `POST /api/v1/admin/users/{user_id}/bans` (creates, building the ban + append-only `created` event inside one transaction), `PATCH /api/v1/admin/user-bans/{ban_id}` (updates, only active bans, verifying no other active ban of the same scope before changing scope), `POST /api/v1/admin/user-bans/{ban_id}/revoke` (revoke + `revoked` event), `GET /api/v1/admin/user-bans/{ban_id}/events` (append-only event history). Enforcement: `yggdrasil_access` intercepts `authenticate` / `validate`, `yggdrasil_join` intercepts `join` / `hasJoined` / Minecraft Services, `minecraft_profile_manage` intercepts profile renames, `texture_upload` / `texture_library_interact` intercept wardrobe uploads and public library copy / submit / report, hits returning `user_ban.forbidden` (in the `auth_forbidden` family). Audit actions `AdminCreateUserBan` / `AdminUpdateUserBan` / `AdminRevokeUserBan`, new entity type `UserBan`, and a new `UserDetailBanSection` on the frontend user detail page (en/zh i18n). Migration `m20260620_000002_user_bans` creates two tables: `user_bans` (with `user_id` CASCADE / `created_by` / `revoked_by` SET NULL FK groups, indexes `idx_user_bans_user_status` / `idx_user_bans_status_created` / `idx_user_bans_expires_at`) and append-only `user_ban_events` (`ban_id` CASCADE / `actor` SET NULL, recording created / updated / revoked with before-after state / scope / expiry, indexes `idx_user_ban_events_ban_created` / `idx_user_ban_events_actor_created`).

- **Yggdrasil upstream session forwarding**: `sessionserver/hasJoined` verification can orchestrate local and remote Yggdrasil-compatible session servers. New table `yggdrasil_session_forward_servers` (migration `m20260620_000001`, seeded with a local provider plus one disabled Mojang remote entry). The session forward service selects servers by `priority` / `weight` to call upstream hasJoined, optionally proxying upstream textures via the new `forwardedTextures` route on a hit. Admin CRUD APIs `GET/POST /api/v1/admin/yggdrasil/session-forward-servers`, `GET/PATCH/DELETE /api/v1/admin/yggdrasil/session-forward-servers/{id}` (all governed by the `settings` operator scope); the frontend gains `AdminYggdrasilForwardingPage` (ordering, health status, enable / texture-forward toggles). Audit: forwarding server create / update / delete and every forwarding check are audited (en/zh i18n). New documentation page "Yggdrasil Forwarding" (en/zh) wired into the docs site navigation.

- **External authentication enhancements**: external auth identities gain a local verification flow for already-verified emails (when the provider callback carries no verified email, local email supplemental verification kicks in); password-based binding of external identities; new auto-provisioning / auto-linking config switches, per-provider allowed email domains filtering, Microsoft tenant configuration (`consumers` / `organizations` / `common` / custom), custom OIDC claim mappings; external auth success provides a redirect toast.

- **Cursor pagination infrastructure**: new `DateTimeIdCursor` / `DateTimeStringCursor` cursor types and the `CursorPage` response structure (`items` / `total` / `limit` / `next_cursor` / `has_more`), providing a unified abstraction for system-wide cursor pagination of list endpoints.

- **Audit action and error code extensions**: new audit actions `admin_create_user_ban` / `admin_update_user_ban` / `admin_revoke_user_ban` (group `admin`) plus Yggdrasil session forwarding server management and forwarding check actions; new entity type `UserBan`. New error codes: `user_ban.not_found` / `user_ban.already_active` / `user_ban.not_active` / `user_ban.duration_invalid` / `user_ban.reason_invalid` / `user_ban.forbidden`.

### Changed

- **Dependency upgrades and MSRV bump**: `sysinfo` to 0.39, `rust-version` (MSRV) raised to 1.95.0; along the way `aws-sdk-s3` / `redis` / `sea-orm` / `sea-orm-migration` / `@base-ui/react` / `@types/node` / `@typescript/native-preview` upgraded, and the unused `papaparse` dependency and its vite chunk removed.

---

**Statistics**:
- 213 files changed, 20810 insertions(+), 4222 deletions(-)
- 4 commits (3 features + 1 dependency upgrade)
- 3 new database migrations (`m20260619_000001` cursor pagination indexes, `m20260620_000001` `yggdrasil_session_forward_servers`, `m20260620_000002` `user_bans` + `user_ban_events`)

## [v0.1.0-alpha.6] - 2026-06-19

### Breaking Changes

- **Storage backends unified; legacy avatars and local texture paths need migration**: texture and avatar storage are merged onto a single `ObjectStorage` backend. (1) avatar storage_keys are uniformly prefixed with `avatar/` (`avatar/user/{id}/v{version}/{size}.webp`); after upgrading, avatars with old keys in the database become unreadable (returning `AvatarNotFound`) — **users must re-upload avatars**; (2) the `config.toml` section `[texture_storage]` is renamed to `[object_storage]` (the old name still loads via `#[serde(alias = "texture_storage")]`), and the default `local_root` changes from `textures` to `storage` — **before upgrading a local deployment, migrate the `textures/` directory to `storage/`, or set `local_root` explicitly**; (3) avatar storage now also supports S3/MinIO (previously local only).

- **Admin authorization model change**: all `/api/v1/admin/*` endpoints no longer require only the `Admin` role; they now accept `Admin` **or** an `Operator` holding the corresponding scope. Third-party scripts using a plain admin token are unaffected; new operator accounts can access the subsets of previously admin-only endpoints granted to them.

- **Admin avatar endpoint path migration**: `GET /api/v1/admin/users/{id}/avatar/{size}` → `GET /api/v1/admin/avatars/users/{id}/{size}`; callers must update paths (the frontend `adminService` is updated in the same change).

- **System config categories regrouped**: `site` / `auth` / `network` / `audit` / `runtime` / `yggdrasil` are split into multiple sub-categories (e.g. `auth.session` / `auth.registration` / `auth.recovery` / `auth.login` / `auth.email_policy` / `yggdrasil.metadata`); the admin settings UI categories and the `SYSTEM_CONFIG_ALLOWED_CATEGORIES` whitelist change accordingly — external scripts querying by old category names must adapt.

### Added

- **Public texture library**: a public skin / cape browsing and adoption system for all users. Public browsing requires no login: `GET /api/v1/texture-library/tags` (tag list, keyword search + pagination), `GET /api/v1/texture-library/textures` (public texture list with `keyword`, `texture_type`, `tag_ids` (comma-separated, up to 16), `tag_search_method`=`all`|`any` defaulting to `all`), `GET /api/v1/texture-library/textures/{texture_id}` (detail). The public library filter is `is_wardrobe_item = true AND visibility = Public`. Logged-in users can `POST /api/v1/texture-library/textures/{texture_id}/copy` to copy a public texture into their wardrobe (body `CopyPublicTextureReq { display_name?: NullablePatch<String> }`; the backend reuses an existing wardrobe entry on hash + user_id + texture_type + model match, otherwise creates a `visibility=Private` copy carrying all of the source texture's tag bindings). Wardrobe endpoint extensions: `GET /api/v1/wardrobe/tags`, `PATCH /api/v1/wardrobe/textures/{texture_id}` (update display_name / visibility), `PUT /api/v1/wardrobe/textures/{texture_id}/tags` (batch-replace tags), and the wardrobe upload `POST /api/v1/wardrobe/textures/{texture_type}` multipart gains optional `name` / `display_name` fields. Data-layer migration `m20260618_000004_texture_library_metadata`: adds `display_name` (VARCHAR 96, null), `library_status` (VARCHAR 24, default `private`, index `idx_minecraft_textures_library_status`) to `minecraft_textures`; creates `minecraft_texture_tags` (`normalizedName` unique, `color` default `#64748b`, `sortOrder`, indexes `idx_minecraft_texture_tags_name_unique` / `idx_minecraft_texture_tags_sort`) and `minecraft_texture_tag_binding` (bidirectional CASCADE, composite unique `idx_minecraft_texture_tag_bindings_unique(texture_id, tag_id)`).

- **Texture library review workflow**: the `MinecraftTextureLibraryStatus` state machine `private` / `pending_review` / `published` / `rejected`. User submission: with `review_required=true` it goes `private`→`pending_review`, otherwise directly →`published` (writing `library_reviewed_at` immediately, reviewer left empty); withdrawing returns to `private` and clears the timestamps. Administrator (`RequireAdminOrScope(OperatorScope::TextureLibrary)`) endpoints: `GET /api/v1/admin/texture-library/textures` (filterable by keyword / texture_type / visibility / library_status / published / tag_ids / tag_search_method), `GET /api/v1/admin/texture-library/textures/{texture_id}`, `POST .../approve` (body `ReviewTextureLibraryTextureReq { review_note?, tag_ids? }`, requires `visibility=public`), `POST .../reject` (`review_note` required, ≤512 chars), `POST .../unpublish` (note optional, side effect: calls `handle_pending_for_texture` to auto-accept all `pending` reports for the texture). Migration `m20260618_000006_texture_library_review` adds `library_submitted_at` / `library_reviewed_at` / `library_reviewer_user_id` (i64 null) / `library_review_note` (text null) to `minecraft_textures` plus indexes `idx_minecraft_textures_library_public` / `idx_minecraft_textures_library_review_queue` / `idx_minecraft_textures_user_library_status`.

- **Texture library report workflow**: new table `minecraft_texture_reports` (migration `m20260618_000007_texture_library_reports`, three FKs: texture CASCADE / reporter CASCADE / handler SET NULL, indexes `idx_texture_reports_status_created` / `idx_texture_reports_texture_status` / `idx_texture_reports_reporter_status`). `MinecraftTextureReportReason`: `inappropriate` / `offensive` / `copyright` / `misleading` / `broken` / `spam` / `other`; `MinecraftTextureReportStatus`: `pending` / `accepted` / `rejected`. User endpoint `POST /api/v1/texture-library/textures/{texture_id}/reports` (body `CreateTextureReportReq { reason required, message? ≤1000 chars }`), with preconditions: texture must be `published` + `visibility=public`, no self-reporting, one `pending` report per user per texture. Admin endpoints `GET /api/v1/admin/texture-library/reports`, `GET .../reports/{report_id}`, `POST .../reports/{report_id}/accept` (side effect: unpublishes the reported texture, `library_status`→`private`, i.e. accept = auto unpublish), `POST .../reports/{report_id}/reject` (changes only the report status); accept/reject both require the report to be `pending`.

- **Wardrobe → public library submission workflow**: regular users submit wardrobe textures into the public library, mounted under the `/api/v1/wardrobe` scope — `POST /api/v1/wardrobe/textures/{texture_id}/library-submission` (preconditions `texture_library_enabled=true`, texture must be a wardrobe item of the current user with `visibility=public`; enters `pending_review` or `published` directly depending on `texture_library_review_required`), `DELETE /api/v1/wardrobe/textures/{texture_id}/library-submission` (withdraw, clearing review fields back to `private`).

- **Operator role and fine-grained management scopes**: `UserRole` gains `Operator` (DB value `"operator"`), forming the `Admin` > `Operator` > `User` hierarchy. The `OperatorScope` enum has 8 values (snake_case, DB length 32): `overview` / `users` / `profiles` / `texture_library` / `audit` / `tasks` / `settings` / `external_auth`. Migration `m20260618_000005_operator_scopes` creates the `user_operator_scopes` table (`userId` + `scope` + composite unique `(user_id, scope)`, FK→users CASCADE). New auth middleware `RequireAdminOrScope(OperatorScope)`: `role.is_admin() || (role == Operator && operator_scopes.contains(scope))`, otherwise `auth_admin_required`; each `/admin/*` sub-route mounts its own scope. Security rule `normalize_role_and_scopes`: a request carrying both `role=Admin` and `operator_scopes` is automatically downgraded to Operator (avoiding scoped super admins); role / status / scope modifications and deletion of the super admin (`id=1`) are always rejected; `AuthUserInfo` loads scopes only for `Operator`. The frontend drives navigation from the `operator_scopes` field of `GET /auth/check`.

- **Self-hosted image captcha system**: JPEG base64 rendered locally via `captcha-rs` (180×54~64 px), no third-party service; the character set excludes easily confused characters (only `2-9 A C D E F G H J K M N P Q R T W X Y`). Verification is triggered per-endpoint by `RuntimeCaptchaPolicy` on `POST /auth/login`, `POST /auth/register`, `POST /auth/users/invitations/{token}/accept`, `POST /auth/register/resend-activation` via `verify_if_required`. Challenge endpoints (public): `GET /auth/captcha/policy` (returns `PublicCaptchaPolicyResp`, each `*_required` = `enabled && sub-switch`), `POST /auth/captcha` (returns `CaptchaChallengeResponse { challenge_id, image_base64, mime: "image/jpeg", expires_in }`). Challenges are stored under cache key `auth:captcha:{challenge_id}` (SHA-256 answer hash + `attempts`/`max_attempts`/`expires_at`), deleted after the failure limit, answers normalized (whitespace stripped + uppercased). Config group `captcha`: `auth_captcha_enabled` (default `false`), `auth_captcha_login_required` / `auth_captcha_register_required` / `auth_captcha_invitation_accept_required` / `auth_captcha_register_activation_resend_required` (all default `true`), `auth_captcha_preset` (`readable` / `balanced` default / `hardened`), `auth_captcha_ttl_secs` (default 120), `auth_captcha_length` (4–8, default 5), `auth_captcha_max_attempts` (1–10, default 3). New config action `preview_captcha` lets the admin panel preview images under different parameters (no audit write). The frontend wires `useCaptchaChallenge` + a `CaptchaField` component into the login / invitation / register / resend-activation forms.

- **CPU texture preview rendering**: new standalone crate `aster-texture-renderer` (CPU-only, no GPU dependency) provides 2D / 3D preview PNGs for the texture library. Public endpoint `GET /api/v1/texture-previews/{hash}/{file_name}` returns `image/png` (via `conditional_bytes_response`). New `texture_preview_*` runtime config: `texture_preview_engine` (`skin-3d` default / `skin-2d`), `texture_preview_quality_profile` (`fast` / `default` / `quality`), `texture_preview_width` / `texture_preview_height` / `texture_preview_background` / `texture_preview_show_outer_layer`, plus 3D parameters (`scale` / `pitch` / `front_yaw` / `back_yaw` / `spacing` / `x_offset` / `y_offset` / `center_y` / `supersampling`) and 2D parameters (`padding` / `spacing`).

- **Audit action and error code extensions**: new audit actions `minecraft_texture_library_submit` / `_withdraw` (group `user`), `minecraft_texture_library_approve` / `_reject` / `_unpublish` (group `admin`), `minecraft_texture_report_create` (group `user`), `minecraft_texture_report_accept` / `_reject` (group `admin`). New error codes: `auth.captcha_required` / `auth.captcha_invalid` / `auth.captcha_expired`, `wardrobe.texture_name_invalid` / `wardrobe.texture_name_taken`, `texture_library.tag_not_found` / `tag_name_invalid` / `tag_color_invalid` / `tag_name_taken` / `texture_not_found` / `disabled` / `texture_not_public` / `texture_not_pending` / `texture_not_published` / `review_note_invalid`, `texture_report.texture_not_reportable` / `self_report_not_allowed` / `pending_exists` / `message_invalid` / `not_found` / `not_pending`.

- **Texture library runtime config**: new `texture_library_enabled` (default `true`) and `texture_library_review_required` (default `true`), exposed to `/api/v1/frontend-config` via `PublicTextureLibraryConfig`; the frontend uses them to control sidebar / footer / homepage CTA visibility.

### Changed

- **Storage backend unified (object_storage)**: the `TextureStorage` trait is renamed `ObjectStorage`, metadata struct `TextureBlobMetadata` → `ObjectBlobMetadata`, factory `create_object_storage()` accepts `""` / `local` / `s3` / `minio`; `AppState.texture_storage` → `object_storage`, runtime trait `TextureStorageRuntimeState` → `ObjectStorageRuntimeState`. `avatar_storage.rs` slims from 174 to 74 lines, dropping local directory cleanup logic (`cleanup_empty_avatar_dirs` / `normalize_absolute_path`) in favor of `object_storage().put_file` / `get_stream` / `delete`. Error code `MinecraftTextureStorageFailed` → `MinecraftObjectStorageFailed`; the wire code string `minecraft_texture.storage_failed` is unchanged (protocol-level compatibility). No schema migration; the config-layer change is cleaned up at startup via `ensure_defaults`'s `delete_deprecated_keys()`. See Breaking Changes above for upgrade impact.

- **Wardrobe texture metadata response structure**: `MinecraftWardrobeTextureMetadata` gains `name` / `display_name` / `library_status` / `tags` / `preview_url` fields; the upload multipart gains optional `display_name` / `name` fields.

- **PWA update detection enhanced**: `usePwaUpdate` extracts `requestServiceWorkerUpdate(reg, reason)` (debug logging per `registered` / `interval` / `visibility` reason, capturing `update()` failures), checks once immediately after successful registration, adds a `visibilitychange` foreground check, and the effect teardown cleans up the interval and listeners; `vite.config.ts`'s `VitePWA.registerType` changes from `prompt` to `autoUpdate`, applying new versions automatically instead of asking the user (this also fixes the old registration interval never being cleaned up).

- **conditional_bytes_response gains a `Content-Length` response header**, affecting client caching and range request behavior for all bytes responses (avatar / static assets / texture / default skins).

- **New system config value type `StringEnum`** (with `string_enum_set` storage) for single-choice enums like the captcha preset; external tools reading the `system_config` table directly must be aware of the new type.

- **Orphan texture cleanup matching tightened**: `maintenance.rs` only matches storage keys consisting of a valid two-digit hex prefix + a 64-digit hex hash, avoiding accidental deletions.

- **Robustness hardening**: the `src`, `main`, `migration` and `aster-texture-renderer` crates enable `clippy::panic` deny; `expect` / `unwrap` / `panic` in shutdown / mail sender / rate limiter / external auth providers / config helpers are replaced with error propagation.

### Removed

- Removed the system config entries `avatar_dir` (with `normalize_avatar_dir_config_value`, `DEFAULT_AVATAR_DIR`), auto-cleaned at startup by `delete_deprecated_keys()`; the avatar root directory is now governed solely by `[object_storage]`.

---

**Statistics**:
- 275 files changed, 33,142 insertions(+), 3,866 deletions(-)
- 4 commits (3 features + 1 refactor)
- 4 new database migrations (`m20260618_000004` ~ `m20260618_000007`), new tables `minecraft_texture_tags` / `minecraft_texture_tag_binding` / `user_operator_scopes` / `minecraft_texture_reports`, new fields `minecraft_textures.display_name` / `library_status` / `library_submitted_at` / `library_reviewed_at` / `library_reviewer_user_id` / `library_review_note`

## [v0.1.0-alpha.5] - 2026-06-18

### Added

- **S3 / MinIO storage backend**: when `texture_storage.backend` is set to `s3` or `minio` (equivalent), `S3TextureStorage` is enabled; `local` keeps the local implementation. Based on `aws-sdk-s3`, compatible with any S3-compatible service such as AWS S3 / MinIO / RustFS (via `endpoint` + `force_path_style`), default region `us-east-1`, timeouts connect 5s / read 30s / operation 60s. New config `[texture_storage.s3].base_path` (in-bucket prefix, default empty). **Key behavior: storage_keys in the database never contain the base_path prefix** — the S3 backend joins `base_path/key` dynamically on every object storage call and still returns the bare key upstream, so local and S3 backends can switch losslessly. Uploads use server-side streaming (`ByteStream::from_path`, content-type fixed `image/png`) with no presigned-URL client uploads. Key sanitization rejects absolute paths / `\` / trailing slashes / `..` / empty segments. 404s map uniformly to `record_not_found`; other SDK errors are logged with the full `http_status`/`code`/`message`/`source chain`. Integration tests verify with rustfs testcontainers.

- **Admin overview workbench**: new `GET /api/v1/admin/overview` (`JwtAuth` + `RequireAdmin`) returning summary / service status / system health / activity trends / recent activity / system info. Summary contains 7 counters (total users, Minecraft profiles, textures, active sessions, active Yggdrasil tokens, processing / pending background tasks); service status contains 5 fixed checks (database / yggdrasil / session / texture_storage showing the backend name / background_tasks, degraded to warning when pending>0); activity trends are fixed 7-day UTC daily aggregates with 4 metrics per day (distinct active users, active players by Yggdrasil auth actions, new textures, Yggdrasil API call counts); system health merges the latest `SystemHealthCheck` and `YggdrasilStorageConsistencyCheck` task results (worst-status merge, failed→Unhealthy, pending→Degraded). The frontend gains `AdminOverviewPage` (route `/admin`: hero health status + health banner + summary cards + trend chart + recent audit + service status + quick entries + system info) and `OverviewTrendChartContent` (Recharts line chart, 4 lines lazy-loaded), plus the `StatusIndicator` component and en/zh i18n.

- **CDN / object storage texture URLs**: new runtime config `yggdrasil_texture_public_base_url` (default empty, `requires_restart=false`). For uploaded textures (with a storage_key), the textures property URL prefers `{texture_public_base_url}/{storage_key}`; if unset it falls back to the existing `{public_base_url}/textures/{hash}` or `/api/yggdrasil/textures/{hash}`; if all three are empty a config error is raised. The `texture_public_base_url` host is automatically added to the skinDomains allowlist (deduplicated). Combined with an S3/MinIO backend, textures can go straight through a CDN / object storage public domain, bypassing the Yggdrasil API routes.

- **Generic HTTP base URL normalization utility**: new `utils/url.rs::normalize_http_base_url` (trim + trailing-slash removal + http/https + host validation, optionally forbidding query/fragment). `normalize_public_base_url`, `normalize_required_public_base_url`, `normalize_gravatar_base_url_config_value` and the S3 `endpoint` normalization all switch to it.

- **Audit log activity aggregate index**: new migration `m20260618_000003_audit_log_activity_indexes` creates the composite index `idx_audit_logs_action_created_user(action, created_at, user_id)` on `audit_logs`, covering aggregate queries like the admin overview's 7-day activity trend `COUNT(DISTINCT user_id) WHERE action IN (...) AND created_at BETWEEN ...` and avoiding full table scans.

- **Docs site navigation regrouped**: the docs site is reorganized from 2 groups into 6 (Getting started / Player usage / Protocol integration / Administration / Deployment / Project reference), with new bilingual pages: usage guide overview, admin guide, quick FAQ, troubleshooting (routed by symptom), launcher setup, documentation contribution guide, and deployment overview (pre-launch checklist / public URLs / reverse proxy / persistence / backup / acceptance). `storage.md`'s S3/minio section is completed from "reserved, not implemented" into full usage documentation (base_path, CORS requirements, CDN URLs), and `configuration.md` documents `yggdrasil_texture_public_base_url` with its CORS requirements.

### Changed

- **Storage consistency check now validates only the storage key format** (performance + security): the old implementation called `exists()` + `get_stream()` per texture and re-hashed SHA-256 comparisons (N streaming reads); the new implementation pulls the full key set with one `list_keys("")` + `HashSet` membership, and hash comparison becomes validating only that storage_key matches the `{hash first 2}/{hash}.png` format. Avoids N+1 head/get_object calls under S3 backends with a large speedup. `TextureErrorKind::Storage`'s protocol_message is unified to "Texture storage failed.", no longer leaking endpoint/bucket internals (security hardening).

- **Textures property URL priority change**: uploaded textures now prefer object storage URLs — after configuring `yggdrasil_texture_public_base_url` the path shape changes from `/textures/{hash}` to `{base}/{storage_key}`; properties cached by clients / launchers refresh naturally, and skinDomains automatically covers the new host.

- **Base URL validation tightened (breaking)**: `public_site_url`, `yggdrasil_public_base_url`, the gravatar base URL and the S3 endpoint now uniformly reject URLs carrying a query or fragment (previously public_base_url silently ignored them). Existing configurations with `?` / `#` now raise validation errors on save.

- **gravatar base URL blank falls back to default**: runtime blank values now fall back to `https://www.gravatar.com/avatar`, previously only trimmed to an empty string.

- **Consistency check failure summary enhanced**: failure summaries now list up to 5 concrete issues (`missing object: texture #N, key K, expected hash H` / `hash/key mismatch: ...`), with "and N more" beyond.

- **Failed runtime task health status fallback**: when `system_health` is None the error status text is used as fallback instead of showing an empty state.

### Fixed

- **External auth provider query N+1**: `external_auth_provider_repo` gains `find_by_ids`; `list_links_paginated` changes from `find_all` (full table scan) + in-memory filtering to a single `WHERE id IN (...)` query, significantly improving performance when the provider table is large.

---

**Statistics**:
- 126 files changed, 8,042 insertions(+), 401 deletions(-)
- 3 commits (1 feature + 1 refactor + 1 docs)
- 1 new database migration (`m20260618_000003`)

## [v0.1.0-alpha.4] - 2026-06-18

### Added

- **Email registration activation flow**: `POST /auth/register` branches on `auth_policy.register_activation_enabled` — when enabled and not the first user, an `Active` user with an empty `email_verified_at` is created, a `RegisterActivation` verification token is issued and an activation email is delivered via outbox inside the transaction, returning `{ expires_in: 0, requires_activation: true }` without setting cookies; the first user (auto-admin) and deployments with activation disabled keep the old immediate-login path. New `POST /auth/register/resend` (with `register_activation_resend` throttling, responses do not leak account existence), and `GET /auth/contact-verification/confirm` dispatches by `VerificationPurpose`: `RegisterActivation` activates the account, writes a `UserConfirmRegistration` audit and 302-redirects to `/login?contact_verification=register-activated`; `ContactChange` submits `pending_email`; `PasswordReset` is not consumed here.

- **Password reset and change**: new `POST /auth/password/reset/request` (sends a `PasswordReset` token by email, throttled by `auth_password_reset_request_cooldown`, fixed response text not leaking account existence), `POST /auth/password/reset/confirm` (consumes the token, 410 when expired, writes `UserConfirmPasswordReset`), `PUT /auth/password` (logged-in change, requires a verified email, validates the current password, forbids old==new; inside one transaction `update_password_in_connection` + `revoke_sessions_for_user` re-issuing the token; logic centralized in the new `auth_service/password_change` module, audit `UserChangePassword`). Frontend gains `/reset-password` and `/force-password-change` routes with status banners.

- **User invitation system**: admin-only. New table `user_invitations` (unique `token_hash`, status pending/accepted/expired/revoked, `invited_by` Cascade, `accepted_user_id` Set Null, four index groups), TTL controlled by the new config `auth_user_invitation_ttl_secs` (default 7 days). Admin endpoints `POST/GET /admin/users/invitations` and `POST /admin/users/invitations/{id}/revoke`; on creation the transaction normalizes the email + validates the local email policy + generates the token + revokes older pending invitations of the same email + delivers the invitation mail via outbox, with the response carrying `invitation_url` and `mail_queued`; public endpoints `GET /auth/invitations/{token}` (no login, returns email / expires_at), `POST /auth/invitations/{token}/accept` (no login; inside one transaction validates pending/not-expired/email policy/email availability, creates an `Active` regular user with a verified email, CAS `mark_accepted_if_pending` guards concurrency, audits `UserRegister`, HTTP 201). Error codes `AuthInvitationInvalid/Expired/Accepted/Revoked`. Audit actions `AdminCreateInvitation`/`AdminRevokeInvitation`, new `AuditEntityType::Invitation`.

- **Invitation mail template**: new `MailTemplateCode::UserInvitation` (`user_invitation`), template files `user_invitation.html` + `user_invitation.subject.txt`, placeholders `{{email}}`, `{{invitation_url}}`, `{{site_name}}`, `{{expires_in}}`; new configurable entries `mail_template_user_invitation_subject` (String) and `mail_template_user_invitation_html` (Multiline), editable in the admin panel's mail template group, with expiry rendered via `format_mail_duration_seconds`.

- **Contact verification token infrastructure**: new table `contact_verification_tokens` (`channel` email / `purpose` register_activation|contact_change|password_reset / unique `token_hash` / `consumed_at`), with the `idx_contact_verification_tokens_single_active` expression unique index (one unconsumed token per user per channel+purpose at a time, multi-DB compatible formulation). Repository `contact_verification_token_repo` provides `create`/`find_by_token_hash`/`find_latest_active_for_user`/`delete_active_for_user`/`mark_consumed_if_unused` (CAS against concurrent consumption)/`delete_expired`. `VerificationChannel` and `VerificationPurpose` are `DeriveActiveEnum`s.

- **Email change flow**: `users` gains a `pending_email` (unique index). `POST /auth/email/change` validates the current account has a verified email and the new email passes the local policy and is unused, then inside one transaction writes `pending_email` + issues a `ContactChange` token + delivers the confirmation email via outbox, auditing `UserRequestEmailChange`; `POST /auth/email/change/resend` is throttled and audits `UserResendEmailChange`; after the confirm endpoint verifies, `pending_email` is promoted to the official email and cleared, auditing `UserConfirmEmailChange`.

- **Forced password change (must_change_password)**: `users` gains `must_change_password` (standalone migration `m20260618_000002`). New module `auth_service/token_scope`: with `must_change_password=true` issued tokens carry a `password_change` claim and requests only pass the `(GET /auth/me, PUT /auth/password, POST /auth/logout)` allowlist, everything else returns `AuthPasswordChangeRequired` (error code `auth.password_change_required`); `auth_service` cross-checks the claim against the DB state in both directions. Frontend `/force-password-change` route + `AuthenticatedGate`/`GuestOnlyGate` guide the redirect when the flag is detected.

- **Admin user creation: generated password + forced change**: `POST /admin/users`'s `CreateAdminUserReq.password` becomes `Option<String>` (when absent the backend generates a temporary password and forces `must_change_password=true`), and username validation uses `validate_auth_username` (the same 4-16 char rule as regular registration). The response becomes `CreateAdminUserOutput { user, generated_password }`. Audit details add `temporary_password_generated`. The frontend `GeneratedPasswordDialog` shows the plaintext temporary password once (read-only + copy, with a not-shown-again notice). `UpdateAdminUserReq` also supports `must_change_password` and the unified 8-128 password bounds. Admin user write paths move from `auth_service` into the new `admin_user_service` module, protecting the `id=1` super admin from role/status changes.

- **User deletion (hard delete + cascade)**: `DELETE /admin/users/{id}` calls `admin_user_service::delete_user`, forbidding deletion of the `id=1` super admin. Cascade order: delete local avatar files + clear fields → per Minecraft profile call `delete_profile_for_user` (unbinding and purging unreferenced texture blobs, revoking Yggdrasil tokens selecting that profile) → delete all wardrobe textures (with blobs) → revoke all browser sessions → revoke all launcher tokens → delete the `users` row (remaining tables cascade via FK `on_delete`). The response `DeleteAdminUserOutput` carries per-stage cleanup counts. Audit `AdminDeleteUser`, marked `danger` tone in the frontend `audit.ts`.

- **Yggdrasil default skins**: `steve.png` / `alex.png` are embedded into the binary via `include_bytes!` (`texture_service/default_skin`); `for_profile_uuid` returns Alex (Slim) / Steve (Default) by the UUID's lowest-bit parity, falling back to Steve on parse failure. `texture_metadata_for_profile` automatically appends the default skin (with `source = Default`) when no skin binding exists, `properties.rs::texture_property_value` now unconditionally emits the textures property to keep protocol-level visibility, and `texture_by_hash` falls back to the embedded default skins on DB misses (200 + `image/png` + immutable ETag + 304 support). Default skin SHA-256 constants are test-guarded.

- **Minecraft Services compatibility layer**: new Bearer-authenticated, Mojang-style `{"path": "..."}` error body endpoints — `POST /minecraftservices/player/certificates` (generates a 2048-bit RSA profile key on the fly with `expiresAt = now+48h`, `refreshedAfter = now+36h`, dummy signature entries), `GET /minecraftservices/privileges` (`permissive_privileges` all on by default), `GET /minecraftservices/player/attributes`, `GET /minecraftservices/privacy/blocklist` (empty), `GET /sessionserver/blockedservers` (404); unmatched paths uniformly 404. New runtime config toggles `yggdrasil_enable_profile_key` (default true) and `yggdrasil_enable_mojang_anti_features` (default true).

- **Yggdrasil metadata extensions**: `YggdrasilMeta` gains `links: { homepage, register? }` (homepage derived from public_site_url; register present only when `allow_user_registration`), and `feature` gains `enable_profile_key`, `enable_mojang_anti_features`, `username_check` (fixed true).

- **Texture source field + ETag/conditional requests**: `MinecraftTextureMetadata` gains a `source` (`bound` / `default`) enum. The new `api/cache` module provides `weak_etag_for_*`, `request_etag_matches` (weak/strong ETags, `*`, lists) and `conditional_bytes_response` (automatic ETag, 304 on match). Frontend static assets, avatars, textures and default skins all adopt ETag + `If-None-Match` 304.

- **Texture dimension validation**: the backend `validate_texture_dimensions` validates per type — skin requires 64×32 or 64×64 uniform scale-up, cape requires 64×32 or 22×17 (legacy 22×17 capes are auto-padded to 64×32). The frontend gains `minecraftTextureValidation.ts` pre-upload validation (MIME/size/PNG signature/pixel count/dimensions, mirroring backend rules), and `PublicYggdrasilConfig` adds `max_texture_upload_bytes` and `max_texture_pixels` passed through for frontend pre-validation.

- **Profile / Wardrobe search filters**: `GET /profiles/minecraft` gains `query` (up to 64) with fuzzy name matching; `GET /wardrobe/textures` gains `keyword` (up to 96) and `texture_type`, with keyword doing hash/mimetype fuzzy + normalized type/model quick matching (typing `skin`/`slim` etc. triggers the corresponding column filter). Query parse errors go through `project_query_config` into `RequestMalformed`, avoiding leaking raw actix error bodies.

- **Skin avatar component**: new `MinecraftSkinAvatar` (crops the head 8×8 region from a skin texture URL using two 8x-scaled pixelated `<img>` overlays, falling back to a User icon on failure without duplicate retries), used on account profiles and admin user/profile detail pages; `MinecraftPreview` becomes `lazy` loaded (three/skinview3d split into a separate vendor chunk) and `MinecraftPreviewPanel` provides Suspense + Skeleton placeholders.

- **Public legal pages**: new `/tos`, `/privacy` routes and a generic `LegalPage` (TOC, Last updated badge, en/zh i18n `public.json.legal.*`); the Footer gains links.

- **Sidebar collapsing**: the desktop shell sidebar supports collapse/expand persisted to localStorage, with a new `AnimatedCollapsible` height-animation container used in the filter toolbar and sub-items.

- **Frontend infrastructure**: new `lib/storage.ts` (unified localStorage/sessionStorage JSON access + SSR guard), `lib/validation.ts` (username/email/password schema sets based on `zod/v4`), `lib/contactVerificationRedirect.ts` / `passwordResetRedirect.ts` (URL state banner parsing), `lib/user.ts` (`getUserDisplayName`), `DateTimeText` (an accessible `<time dateTime title>` wrapper replacing site-wide inline `formatDateTime`), `AuthFormPrimitives` (shared atoms for login/init/reset/forced-change/invitation forms), `GeneratedPasswordDialog`.

- **Yggdrasil API documentation**: new `developer-docs/{en,zh-CN}/yggdrasil-api.md` (a complete protocol implementation guide: route roots, metadata, authserver/sessionserver/texture APIs, the Minecraft Services compatibility layer, wire fields, error shapes, runtime config, OpenAPI, testing boundaries), and `docs/guide/profiles.md` now recommends the controlled rename API with a warning against direct database edits.

### Changed

- **Password length cap tightened (breaking)**: `validate_password` changes from 8-256 to 8-128 (frontend `passwordSchema` in sync); admin create/update user password validation uniformly uses `validate_optional_auth_password`.

- **Admin user creation response shape (breaking)**: the `POST /admin/users` response changes from `AdminUserInfo` to `CreateAdminUserOutput { user, generated_password }`; consumers must read `.user`.

- **Emails lowercased (breaking)**: `normalize_email` uniformly lowercases before persistence and lookup at registration, invitations, admin user creation, email change and other entry points.

- **Yggdrasil authentication requires a verified email (breaking)**: `yggdrasil_service/auth::authenticate` rejects accounts with an empty `email_verified_at` before password verification (non-activated accounts cannot log in via Yggdrasil), still returning `InvalidCredentials` externally to avoid leaking status.

- **Coarse external auth toggles removed (breaking)**: runtime config entries `external_auth_enabled`, `external_auth_auto_register` and the `external_auth` category constant (with i18n keys) are removed. External auth provider management itself (AdminExternalAuthPage, related routes and repos) remains usable; deployments depending on those two keys must migrate.

- **Cache policy unified**: the `avatar_image_response` helper is removed; `AVATAR_CACHE_CONTROL`/`AVATAR_CONTENT_TYPE`/`TEXTURE_CACHE_CONTROL` are promoted, and all avatar, static asset and texture routes go through `conditional_bytes_response`.

- **Public Yggdrasil config**: `PublicYggdrasilConfig` gains `max_texture_upload_bytes` and `max_texture_pixels`; the frontend `frontendConfigStore` exposes them in sync to drive pre-validation.

- **Local email policy error codes**: allowlist/blocklist rejections now use `validation_error_code` responses (`AuthEmailNotAllowlisted`/`AuthEmailBlocked`) so the frontend can show targeted messages.

- **Audit action extensions**: 9 new audit actions (`user_confirm_registration`, `user_request_email_change`, `user_resend_email_change`, `user_confirm_email_change`, `user_request_password_reset`, `user_confirm_password_reset`, `admin_create_invitation`, `admin_revoke_invitation`, `admin_delete_user`) and the `Invitation` entity type.

- **Registration endpoint response type**: the frontend `authService.register` changes from `AuthTokenResponse` to `RegisterResponse { expires_in, requires_activation }`; callers decide between showing the activation notice and entering the workbench based on `requires_activation`.

- **Properties building**: `build_profile_properties` no longer checks `textures.is_empty()` and unconditionally builds the textures property to support default skin injection.

- **Admin settings / about pages**: the settings page drops the category description cards and per-group count badges; the about page links to the external docs site and adjusts brand mark size and resource link icons.

### Fixed

- **Error response consistency**: list query parse errors uniformly go through `project_query_config` into `RequestMalformed`; local email policy rejections use error-coded responses, avoiding leaking raw actix error bodies.

- **Accessibility**: site-wide timestamps wrapped in `<time dateTime title>` (`DateTimeText`) so screen readers and browsers get machine-readable time, with visible text still formatted per the i18n locale.

- **Route scroll behavior**: `AppLayout` auto-scrolls to top on route change (without hash), preserving position for hash-anchored links.

- **Auth chain logging**: `auth::check`/`auth::me` gain `tracing::debug!` for token chain troubleshooting.

### Removed

- Removed config entries `external_auth_enabled`, `external_auth_auto_register` and the `external_auth` category (with i18n keys).
- Removed the `avatar_image_response` inline helper and site-wide inline `formatDateTime` calls (unified onto `DateTimeText`).

---

**Statistics**:
- 258 files changed, 29,992 insertions(+), 5,818 deletions(-)
- 4 commits (4 features)
- 2 new database migrations (`m20260618_000001`, `m20260618_000002`), new tables `contact_verification_tokens`, `user_invitations`, new fields `users.pending_email`, `users.must_change_password`

## [v0.1.0-alpha.3] - 2026-06-16

### Added

- **Unified list endpoint pagination**: profiles, wardrobe, sessions, passkeys, external auth link/provider and other list endpoints move from bare arrays to offset-paginated responses. Affected endpoints return `OffsetPage<T>` (with `items` / `limit` / `offset` / `total`): `GET /profiles/minecraft`, `GET /wardrobe/textures`, `GET /auth/external-auth/providers`, `GET /auth/external-auth/links`, `GET /admin/users/{id}/minecraft-profiles`; the auth_session / minecraft_texture / external_auth_identity / passkey repositories gain `list_by_user_paginated` with matching service-layer pagination wrappers.

- **Account area APIs and workbench**: the `/account` route group lands. `GET /account/overview` returns the current user's profile count and the 5 most recent activities (audit logs); `GET /account/audit-logs` provides paginated + filtered (action / entity_type / entity_id / time range) + sorted audit log queries for the current user, with the user_id boundary enforced server-side and not overridable by the frontend. Frontend counterparts: `accountService`, the `AccountOverviewPage` workbench and `AccountAuditPage` (`/account/audit`), with en/zh i18n.

- **Frontend navigation and route architecture refactor**: unified shell — `AccountShell` and `AdminShell` merge into a single parameterized `AppShell`; route guards become standalone components `AuthenticatedGate` / `GuestOnlyGate` / `AdminOnlyGate` / `InitGate`; `RouteAccessState` replaces silent redirects, showing contextual notices instead of silent redirects on denial; all paths centralize into `routePaths.ts` with dynamic segment helpers. Navigation becomes collapsible `ShellNavSection` structures by account / admin partitions. Theme switching becomes a dual-icon crossfade animation and adds `data-theme-surface` (AsterDrive-style soft transitions); the password strength meter adopts red / amber / emerald tiers; the topbar search is removed and large chunks get a PWA precache exclusion list.

### Changed

- **Route and naming normalization (breaking)**: `/dashboard` → `/account`, `/dashboard/admin/*` → `/admin/*`; legacy `/auth`, `/dashboard/launcher` and legacy `/app/*` routes are removed with no automatic redirects kept. Page names unified: `ProfilesPage` → `MinecraftProfilesPage`, `WardrobePage` → `TextureWardrobePage`, etc.; common components migrate from the `panel/` namespace to `common/`; i18n splits `dashboard.json` out into `account.json` plus new route status strings.

- **List response format (breaking)**: the affected list endpoints change from bare arrays to `{ items, limit, offset, total }` pagination objects; third-party / custom clients must adapt.

- **Audit sort type sharing**: `AdminAuditLogSortBy` renames to `AuditLogSortBy`, with sort query handling moved into `audit_service::filters`, shared between user and admin queries.

### Removed

- Removed the developer-facing legacy concept pages: the Yggdrasil info page, diagnostics panel (`ServiceDiagnosticsPanel` / `useServiceDiagnostics` / `diagnosticsService`), API catalog (`EndpointCard` / `SectionTitle` / `AccessBadge`), forge onboarding (`FoundationSummary` / `ModuleRail`), `ExternalAuthPage`, `AuthPage`, `AdminConfigPage`, `AdminYggdrasilPage`, `WorkbenchPage`, and `legacyRedirects`.

---

**Statistics**:
- 148 files changed, 6,840 insertions(+), 4,050 deletions(-)
- 2 commits (2 features)
- No new database migrations

## [v0.1.0-alpha.2] - 2026-06-16

### Added

- **Profile rename and token temporary invalidation**: both users and administrators can rename Minecraft profiles (user endpoint `PUT /api/v1/profiles/minecraft/{uuid}/name`, admin endpoint `PUT /api/v1/admin/minecraft-profiles/{uuid}/name`). On rename, Yggdrasil tokens bound to the profile enter a temporarily-invalidated state — blocking `validate` / `join` but allowing `refresh` (clearing invalidation and issuing a new token with the new name), forcing launchers to pull updated profile metadata before play. Name uniqueness validation (rejecting duplicates, same-name treated as no-op); new migration `m20260616_000001` adds `temporarily_invalidated_at` to `yggdrasil_tokens`, recording a `MinecraftProfileRename` audit event (old name / new name / invalidated token count); rename dialogs added on the user profile page and the admin profile detail page with en/zh i18n and audit display.

- **Yggdrasil protocol rate limiting**: dedicated token-bucket rate limits for `authserver/authenticate` and `authserver/signout` (anti credential stuffing). Based on the governor keyed limiter, bucketed by normalized username (trim + lowercase), with independent buckets for `authenticate` and `signout`; on trigger it returns `429` + `Retry-After` with an error body following the authlib-injector protocol format (`TooManyRequestsException`). Reuses the `rate_limit.auth` tier config.

### Fixed

- **Yggdrasil protocol**: the `uploadableTextures` profile property previously hardcoded `signature: None`, violating the authlib-injector spec. Now, in the `unsigned=false` and sessionserver `hasJoined` server-side verification scenarios, the property is signed with the RSA private key just like the textures property, letting servers fully verify all profile properties.

### Changed

- **Rate limiting enabled by default**: `RateLimitConfig.enabled`'s default changes from `false` to `true`, with `config.example.toml` in sync. New deployments enable rate limiting for authentication-class requests by default; existing deployments' explicit `config.toml` values take precedence and are unaffected.

- **Docs**: corrected the `clientToken` behavior description in `invalidate` — per the Yggdrasil spec, invalidate validates only `accessToken` and `clientToken` plays no part in revocation (endpoint behavior unchanged, only the previously misleading documentation corrected, en/zh in sync).
- **Docs**: the signature wording for `hasJoined` and `profile/{uuid}` generalized from "textures property signature" to "profile properties signature", aligned with the new signing behavior (en/zh in sync).

---

**Statistics**:
- 64 files changed, 2,108 insertions(+), 50 deletions(-)
- 4 commits (3 features + 1 CI)
- 1 new database migration (`m20260616_000001`)

## [v0.1.0-alpha.1] - 2026-06-16

### Release Highlights

**The first public release of AsterYggdrasil!** A self-hosted Minecraft skin station and Yggdrasil authentication server, distributed as a single binary, written in Rust, MIT licensed, fully authlib-injector compatible.

- **Complete Yggdrasil protocol** — authserver (authenticate / refresh / validate / invalidate / signout) + sessionserver (join / hasJoined / profile), RSA 4096-signed texture properties
- **Skin station and wardrobe** — skin / cape upload (1.8 + legacy dimension validation, PNG sanitization), SHA-256 deduplication, avatar WebP generation, multi-slot profile texture management
- **Multiple login methods** — password (argon2) + Passkey / WebAuthn + third-party (OIDC / OAuth2 / GitHub / Google / Microsoft / QQ)
- **Multi-database support** — SQLite / MySQL / PostgreSQL, SeaORM migrations with unified time columns
- **Enterprise-grade infrastructure** — runtime hot config, Redis / in-memory cache, Prometheus metrics, audit logs, background task engine, SMTP outbox mail
- **Frontend panel** — React 19 + Vite 8 + Tailwind 4, skinview3d 3D preview, rust-embed embedded into the single binary

### Added

- **Yggdrasil authentication protocol**
  - Full authlib-injector protocol implementation: authserver (authenticate / refresh / validate / invalidate / signout) and sessionserver (minecraft/join, minecraft/hasJoined, minecraft/profile/{uuid}, api/profiles/minecraft)
  - Access tokens stored as SHA-256 hashes with client token comparison, per-user active token cap trimming, expiry / revocation cleanup
  - join flow uses the serverId SHA-256 as cache key (shared cache, TTL 30s); hasJoined optionally validates the client IP against proxy traversal
  - RSA 4096 + SHA-1 PKCS#1 v1.5 signing of the textures property, the private key auto-generated and persisted on first start, graceful degradation without one
  - `/api/yggdrasil` metadata endpoint returns signaturePublickey / skinDomains / serverName / feature.nonEmailLogin
  - Texture properties base64-JSON serialized per the authlib-injector spec (timestamp / model included), with an independent YggdrasilError error mapping layer that does not pollute the global envelope

- **Account authentication and sessions**
  - `/auth/setup` first-admin bootstrap, `/auth/register` regular registration (disableable at runtime), the first registered user automatically becomes Admin
  - Login accepts email or username identifiers, argon2 password verification, and the super admin (`id=1`) role / status cannot be downgraded
  - JWT dual tokens (HS256): access 15 minutes and refresh 7 days by default, jti rotation on the auth_sessions table with replay detection
  - session_version global session invalidation: password change / user disable / revoke_all immediately voids all existing tokens
  - Session list, single-session revocation, revoke-all-except-current, expired session background cleanup, all audited

- **Passkey / WebAuthn passwordless login**
  - Based on webauthn-rs, enforcing Discoverable Credential (resident_key=Required) + user_verification=Required
  - Two-phase registration / login (challenge cached with TTL 300s), with conditional UI (autofill) re-verification
  - Relying Party derived from public_site_url as rp_id / rp_name, multi-origin allowlist, HTTP allowed on localhost
  - Users self-list / rename / delete passkeys; successful login issues the same JWT dual tokens as password login

- **Third-party login / external authentication**
  - Six providers: OIDC, generic OAuth2, GitHub, Google, Microsoft, QQ, with a unified trait + registry dispatch
  - OIDC via openidconnect 4.0 with issuer discovery, PKCE, nonce validation, ID Token claims
  - Login flow (state / nonce / pkce persisted, TTL 5 minutes) supports auto-provisioning users and verified-email auto-binding
  - Account binding / unbinding (constant-time argon2 + dummy hash against enumeration), email domain allowlist
  - Provider callbacks without a verified email trigger the local email supplemental verification flow (TTL 30 minutes, idempotent confirm)

- **Mail system**
  - lettre 0.11 SMTP (implicit TLS 465 / STARTTLS / plaintext), outbox mode writing only the table inside transactions with background batched claim delivery
  - Stepped backoff retries (5 / 15 / 60 / 300 / 900 / 1800s, up to 6 attempts), stale rows safely claimed by multiple workers
  - Seven built-in templates (registration activation / email change confirmation / password reset / reset notice / change notice / email verification / login verification code), subject / html / text three-part
  - Templates stored in system_config, editable at runtime; delivery success / failure both audited; admins can send test emails

- **Textures / skins / profiles / wardrobe**
  - skin + cape upload supporting default / slim models, multipart streaming to disk with realtime oversize rejection
  - Decoded via the image crate and rewritten as clean RGBA8 PNG (against malicious metadata / APNG), with PNG bomb pixel pre-checks
  - 1.8 (64x64) + legacy (64x32) skin dimension validation; legacy 22x17 capes auto-padded to 64x32
  - SHA-256 content fingerprint deduplication with reference-counted deletion (blobs deleted only at zero references); wardrobe textures can bind multiple profiles for reuse
  - Avatars support none / Gravatar / local upload, center-cropped square 512 / 1024 WebP generation, versioned + immutable caching
  - Maintenance tools: legacy textures to wardrobe, duplicate fingerprint merging, storage consistency inspection (missing / mismatched / orphan blobs)

- **Storage backends**
  - TextureStorage async trait abstraction (put / get_stream / delete / exists / metadata / list_keys)
  - LocalTextureStorage filesystem implementation with storage key path sanitization against directory traversal
  - S3 / minio config structs reserved (explicitly rejected at initialization), interface contracts and test skeletons in place

- **Database and migrations**
  - 4 migrations organized by sea-orm-migration (foundation / Yggdrasil profiles / textures / passkeys)
  - Full modeling of 18 tables, all with foreign key cascades and unique indexes
  - Multi-DB compatibility: time.rs unified time columns (MySQL datetime(6) / PG+SQLite timestamptz), migrations write no backend-specific SQL
  - Yggdrasil domain strong constraints: profile UUID / name unique, tokens stored hashed, ON DELETE SET NULL / CASCADE

- **Background task engine**
  - Persistent background_tasks table (kind / status / payload / result / steps / progress / attempt / lease)
  - Lease-based concurrency: processing_token CAS claim + heartbeat renewal + lane capacity re-check against oversell
  - Three retry tiers (Auto / Manual / Never), auto retries at 5 / 15 / 60 / 300s increments, graceful shutdown releases back to Retry
  - Step-level progress (TaskStepInfo), cleanup_expired purges terminal-task temp directories

- **Audit logs**
  - Fully asynchronous fire-and-forget: 4096 buffer + 100 batch flush, degraded to direct writes when full, never blocking business
  - 47 AuditActions × 14 EntityTypes across nine groups (login / config / user / admin / task / mail / external auth / Minecraft / Yggdrasil)
  - build_audit_presentation generates structured summary / target / detail messages for frontend rendering
  - Runtime-controlled recorded_actions + retention_days (default 90) auto-cleanup, admin-side multi-dimensional filtered pagination

- **Config system**
  - Static toml (data/config.toml, auto-generated on first start) + ASTER\_\_SECTION\_\_KEY environment variable overrides with automatic type inference
  - 80+ runtime configs persisted to system_config, ConfigDef centrally defining type / default / requires_restart / is_sensitive, hot-applied via a parking_lot::RwLock
  - normalize_system_value performs trim / type / range / cross-field validation (e.g. credentials=true forbids origins=*)
  - Path sandboxing (rejects beyond base_dir / SQLite URLs), deprecated key rejection, Primary / Follower node modes

- **Cache**
  - Unified CacheBackend trait + three backends: memory (moka 64MiB + weigher + TTL) / redis (ConnectionManager + 250ms timeout) / Noop
  - set_bytes_if_absent atomic placement (ReservationSet + dashmap), once-only claim semantics
  - Redis failure circuit breaking: skip Redis for memory during a 5s cooldown, with a single transition log on recovery

- **Metrics**
  - Prometheus under the metrics feature: HTTP requests / latency, DB queries, auth events, background tasks, pending counts and other metric families
  - sysinfo periodic RSS / CPU / uptime sampling (primary node)
  - MetricsMiddleware records per match_pattern route labels, short-circuiting when disabled

- **Runtime and logging**
  - tracing structured logging (text / json), level / file output / daily rotation / max_backups configurable
  - Graceful shutdown (SIGINT / SIGTERM): background tasks (30s grace) → audit flush → DB close
  - Panic hook dual-channel recording, background task catch_unwind converting to failed results
  - primary starts 9+ periodic tasks (mail / token / audit / task / texture cleanup, etc.), exponential backoff + wakeup event + jitter
  - Optional jemalloc global allocator (with stats / profiling), TrackingAlloc heap-peak statistics by default

- **HTTP middleware**
  - Runtime CORS (policy built live from RuntimeConfig, Vary maintained)
  - actix-governor four rate-limit tiers (auth / public / api / write), trusted_proxies CIDR parsing XFF for keys, 429 with Retry-After
  - Security response headers (X-Frame-Options / Referrer-Policy / X-Content-Type-Options)
  - Request-ID (UUID v4 + X-Request-ID response header + info_span log correlation)
  - CSRF double submit (cookie vs X-CSRF-Token) + Origin / Referer / Sec-Fetch-Site source validation
  - JWT cookie first + Bearer fallback, JwtAuth / RequireAdmin middleware

- **Error handling**
  - Unified AsterError with stable AsterErrorCodes (80+ snake_case codes like auth.credentials_failed / config.validation_failed)
  - Yggdrasil protocol endpoints use an independent error mapping that does not pollute the global envelope

- **Admin API**
  - User management (filter / sort / paginate / CRUD / avatar / one-click revoke all sessions)
  - Minecraft profile management (view / delete / batch delete textures by hash)
  - System config management (list / write / Schema / template variable metadata / actions like sending test emails)
  - Audit log queries, background task management (retry / cleanup), external auth provider CRUD + connection testing
  - System info (version / build time), Admin scope enforcing JWT + admin + trusted-proxy rate limiting

- **Frontend panel**
  - React 19 + TypeScript (tsgo native preview) + Vite 8 + Tailwind CSS 4 + @base-ui/react (shadcn)
  - Zustand 5 state, react-router-dom 7 routing, axios HTTP, vite-plugin-pwa offline
  - skinview3d 3D skin preview, react-image-crop avatar cropping, i18next en/zh bilingual
  - Pages: login / init / external auth callback / personal settings / profiles / wardrobe / workbench; admin users / profiles / config / audit / tasks / external auth / Yggdrasil info / about
  - Vitest unit tests + Playwright E2E full flows, openapi-typescript reverse-generated API types

- **API documentation**
  - utoipa 5 + utoipa-swagger-ui 9, Swagger UI and OpenAPI JSON mounted under debug + openapi features
  - api-docs-macros per-route path annotations, static openapi.json generation + frontend type reverse-generation

- **Test suite**
  - Rust integration tests ~200+ cases / ~15000 lines covering authentication (incl. passkeys) / OAuth2 / OIDC / Yggdrasil (47 cases) / CORS / cache / config / audit / admin tasks / multi-database backends
  - Frontend unit tests (stores / pages / i18n / CSS) + Playwright E2E full flows

- **Deployment and build**
  - Multi-stage Dockerfile: Node 24 + Bun building the frontend, Rust 1 Alpine building the backend (precompiled dependency cache layer + strip)
  - Final image on alpine:3.23 with built-in SQLite, non-root (UID 10001), built-in HEALTHCHECK
  - docker-compose out of the box (mounting ./data), image ghcr.io/astercommunity/asteryggdrasil
  - Frontend rust-embed embedded into the binary with ./frontend-override runtime override, CSP / PWA / SPA fallback / tiered caching
  - Bilingual docs site (quick start / config / storage / profiles / Yggdrasil API / textures / launcher login / audit tasks / Docker)

### Dependencies

- **Web**: actix-web 4.13, actix-governor 0.10, actix-multipart 0.7
- **ORM**: sea-orm 2.0.0-rc.40 (SQLite / MySQL / PostgreSQL) + sea-orm-migration
- **Auth**: jsonwebtoken 10, argon2 0.5, webauthn-rs 0.6.1-dev, openidconnect 4.0
- **Mail**: lettre 0.11 (rustls)
- **Crypto / signing**: rsa 0.10, sha1 0.11, sha2 0.11, md-5 0.11
- **Cache**: moka 0.12, redis 1.2
- **Image**: image 0.25 (jpeg / png / gif / webp)
- **API docs**: utoipa 5.5, utoipa-swagger-ui 9.0
- **Runtime**: tokio 1, tracing 0.1, tracing-subscriber 0.3
- **Allocator**: tikv-jemallocator 0.7 (optional)
- **Frontend**: React 19, Vite 8, Tailwind CSS 4, @base-ui/react, Zustand 5, react-router-dom 7, skinview3d 3.4, axios, i18next 26

---

**Statistics**:
- 596 files changed, 130,592 insertions(+)
- 2 commits
- Rust ~55,500 lines (src + migration + macros), tests ~15,300 lines
- 189 frontend TS/TSX files
- Rust Edition 2024, MSRV 1.94.0

[Unreleased]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.2...HEAD
[v0.1.0-beta.2]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-beta.1...v0.1.0-beta.2
[v0.1.0-beta.1]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.6...v0.1.0-beta.1
[v0.1.0-alpha.6]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.5...v0.1.0-alpha.6
[v0.1.0-alpha.5]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.4...v0.1.0-alpha.5
[v0.1.0-alpha.4]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.3...v0.1.0-alpha.4
[v0.1.0-alpha.3]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.2...v0.1.0-alpha.3
[v0.1.0-alpha.2]: https://github.com/AsterCommunity/AsterYggdrasil/compare/v0.1.0-alpha.1...v0.1.0-alpha.2
[v0.1.0-alpha.1]: https://github.com/AsterCommunity/AsterYggdrasil/releases/tag/v0.1.0-alpha.1
