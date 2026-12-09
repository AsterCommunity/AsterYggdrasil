# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Texture search** — The public texture library, the wardrobe and the admin library listing accept `q`: one case-insensitive substring matched against the display name, tag names and the uploader's username and display name (never e-mail). Results are ranked display name, then tag, then uploader, then newest; the cursor gains `rank`, sent back as `after_rank` (required with `q` when paginating, rejected without it). Blank `q` keeps the existing listing; `keyword` stays as a filter. Migration `m20261201_000001_texture_search_indexes` adds database-maintained indexes (SQLite FTS5 trigram tables with triggers, PostgreSQL `pg_trgm` GIN indexes — it installs the `pg_trgm` extension, MySQL ngram `FULLTEXT` indexes created without stopwords); it is reversible. Visibility and moderation filters stay in the query, so public library search never shows private, unpublished, rejected or withdrawn textures (owners still find their own, and the admin listing all). Startup refuses a schema with missing search indexes or triggers, or SQLite without FTS5 trigram support. Chinese text is searchable on every backend; accents are significant on SQLite and PostgreSQL and follow the column collation on MySQL. The library page's search box uses `q`. (#115)

- **Configurable frontend roots** — A static `[frontend]` section replaces the hard-coded `./frontend-override` directory: `app_dir` replaces the embedded app, `landing_mode = "builtin" | "dir" | "disabled" | "redirect"` with `landing_dir` / `landing_redirect_url` controls the landing page, and `landing_csp` sets the landing page's CSP. A configured directory replaces its side wholesale instead of being filled in per file from the embedded build; lookups are confined to the canonical root (symlinked roots allowed, escaping symlinks and dot-files refused). See the new Custom Frontend guide. `./frontend-override` is still honoured for this release with a deprecation warning and will be removed in the next one; builds placed there must be rebuilt for the `/app/` base.

- **Offline database migration** — `database-migrate` copies all instance tables between SQLite, PostgreSQL, and MySQL 8.0.13+, with read-only preview/verification, explicit write confirmation, exclusive target apply, atomic batch checkpoints/resume, sequence reset, and row-count/unique/foreign-key checks. Like Drive, apply creates its CLI-private checkpoint table on demand outside product migrations. Sources must have current product schemas and stable primary keys; SQLite endpoints must be persistent files, and PostgreSQL targets require direct connections or session pooling. SQLite read-only inspection may create WAL sidecars. Lossy conversions, unsupported schema semantics, and incomplete finalization block migration or cutover readiness. Reports distinguish skipped constraint checks from zero conflicts and direct superseded migrations to a fresh empty target rather than an impossible resume. URLs support environment input and are redacted in reports, errors, and checkpoints. Texture objects are not moved; storage keys are preserved. (#69)

- **Backend-owned permission labels** — Permission label translations now live next to the descriptors in the model crate and are served by `GET /api/v1/permissions/localizations?locale=` for any signed-in account. Locales resolve exact, then parent tag (`zh-CN` → `zh`), then `en`; responses report `requested_locale` / `resolved_locale` and carry a strong ETag with `304 Not Modified` and `Cache-Control: private, no-cache`. A missing or drifting translation fails startup instead of reaching users. The panel installs the bundle per language and falls back to its static keys, then to the descriptor's English `label`. Descriptor `label` values now come from the same table, so some English labels change (for example `Overview` → `Admin overview`). (#47)

- **Build identity** — `aster_yggdrasil version [--json]` reports the package version, Git revision and working-tree state when known, target, profile, compiled features, and build time without loading instance configuration. Like AsterDrive, Cargo watches `src/`, `crates/`, known Git files and Git metadata; commits and explicit revision overrides refresh the identity, while `target/` artifacts and newly created root-level scratch files do not trigger it. (#68)

### Breaking Changes

Before upgrading, work through the [upgrade checklist](https://yggdrasil.astercosm.com/en/deployment/upgrade): it lists the config changes that refuse startup, the ones startup migrates, the manual `config.toml` edits and the database migration notes for this release.

- **Every user signs in again once after upgrading** — Site session tokens now name the account by its public UUID instead of its numeric id (AsterForge `0.1.0-beta.1`). Migration `m20261208_000006_end_integer_subject_sessions` deletes every stored refresh session, so each web session ends once and users sign in again; Yggdrasil launcher tokens are not affected. Before the Forge table imports below, migration `m20261207_000001_require_canonical_public_ids` checks that every `users.public_uuid` is a canonical lowercase UUID v4; otherwise the upgrade stops before the legacy tables are imported. On SQLite and PostgreSQL the whole run is rolled back and the database is unchanged; on MySQL, whose DDL commits as it runs, Forge's new tables and any earlier pending product migrations stay applied, so restore the backup before starting an older release. The error lists up to 20 user ids to fix (no value is regenerated).

- **Forge-owned tables; stop every instance before upgrading** — Runtime config, the mail outbox, audit logs, scheduled tasks and runtime leases move to AsterForge's own tables (`aster_forge_system_config`, `aster_forge_mail_outbox`, `aster_forge_audit_logs`, `aster_forge_scheduled_tasks`, `aster_forge_runtime_leases`), which Forge's migrations create (recorded in `aster_forge_migrations`) before the product's. Migrations `m20261208_000001`–`000005` copy the rows and drop the old tables; they are irreversible, so back up the database first and restore that backup to roll back. This is a hard cutover: stop every running instance before the new one migrates, since an old instance would keep using the dropped tables. Scheduled tasks move to the `com.astercosm.yggdrasil` namespace. Offline `database-migrate` copies the new tables. Startup, and `database-migrate`'s preflight, now refuse before changing anything a database that holds an installation's tables (`users`, `user_profiles`, `auth_sessions`) without its product migration history, and a history this release does not know or with a gap; there is no upgrade floor, so every released version upgrades directly.

- **`[logging]` has a new shape** — `level` is one of `off`, `error`, `warn`, `info`, `debug`, `trace`; per-module levels go in `targets`; outputs are a `[[logging.outputs]]` list of `kind = "console"` (`format`) and `kind = "file"` (`path`, `format`, `rotation`, `retention`). Startup migrates the earlier `format`, `file`, `enable_rotation` and `max_backups` keys, which earlier releases wrote into the generated `data/config.toml`, into one `[[logging.outputs]]` entry, after saving the previous file as `config.toml.bak-<UTC timestamp>`; the upgrade checklist shows the mapping. It refuses to start instead when one of them cannot be carried over (`outputs` set as well, a `format` other than `text` or `json`, which earlier releases wrote as text, or `max_backups = 0`), when an `ASTER__LOGGING__*` variable sets one of them (environment variables are never rewritten), or when the file needing the migration is read-only. A log file that cannot be opened and an invalid `RUST_LOG` also refuse startup; a valid `RUST_LOG` replaces `level` and `targets`. Events from Forge use its field vocabulary (for example `task.name` became `task`), so log queries on those fields need updating. See the configuration guide.

- **`ASTER__` variables are read verbatim; colliding ones refuse startup** — Environment overrides are no longer coerced before deserialization, so a string value that looks like a number or a boolean (`007123`, `1.50`, `TRUE`) reaches its field unchanged; typed fields still parse from the string. HMAC secrets set this way that earlier releases coerced (for example `ASTER__AUTH__JWT_SECRET`) now read differently, so tokens signed with them stop verifying; the one-time sign-out above covers this. Two variables that set the same key (`ASTER__AUTH__JWT_SECRET` and `aster__auth.jwt_secret`), or one key and something below it, now refuse startup, since config-rs applied them in random order; the error names the variables and the key, never a value.

- **Startup refuses invalid network and rate-limit settings** — A malformed `network_trust.trusted_proxies` entry now stops startup, and so does a cache configuration error (an unknown backend, a malformed Redis URL, a refused Redis login) in every deployment profile; a `single` instance still starts on a memory cache only while Redis is unreachable. With the Redis cache, rate-limit buckets are shared by every instance, and `rate_limit.redis_eviction` (default `require_no_eviction`) refuses to start when Redis may evict keys; set `accept_eviction_risk` to start anyway. These cache and Redis checks run before the database migrations, so a refused start leaves the database untouched. When an instance limits through Redis and Redis stops answering while it runs, the `auth` tier and Yggdrasil `authenticate`/`signout` refuse requests and the other tiers fall back to per-process limits; a `single` instance that started on the memory fallback limits every tier per process.

- **Reverse-DNS runtime identifiers; stop every instance to upgrade** — The scheduled maintenance lease is now `com.astercosm.yggdrasil.background-tasks` (was `aster_yggdrasil.background_tasks`), the config reload channel is derived from the namespace and the Redis database number of `config_sync.endpoint` (`com:astercosm:yggdrasil:config_reload:db<N>`; the earlier default topic was `aster_yggdrasil.config_reload`), and config reload messages and scheduled task dedupe keys use the `com.astercosm.yggdrasil` namespace. Old and new instances hold different leases and ignore each other's reload hints, so upgrade a multi-instance deployment by stopping every instance and then starting the new release; a rolling upgrade is not supported for this release. The `config_sync.topic` setting is gone: a `topic` in `config.toml` is removed at startup (a backup of the file is written first), and an `ASTER__CONFIG_SYNC__TOPIC` environment variable refuses startup. Two deployments that shared one Redis and told apart by their topics now need different database numbers in their `config_sync.endpoint` URLs. No data migration is needed for the lease; stored scheduled tasks move to the new namespace in the scheduled task import. (#140)

- **External sign-in failures say who has to act** — A failed external sign-in is classified by AsterForge: a provider that cannot answer now (unreachable, an outage, HTTP 408, 429 or 5xx without an error code that says otherwise, a rate limit) answers `503 external_auth.error`; a provider whose settings or replies are wrong (a refused client, a missing or wrong discovery document, any other HTTP status without an error code, a malformed reply) answers `503 external_auth.provider_misconfigured`, because only an administrator can fix it; a refused grant or an identity that failed a check answers `401 auth.credentials_failed`. The provider's error code decides before the HTTP status, so a used code refused with a 5xx is a refused sign-in. The admin provider test answers the misconfigured case with `400 external_auth.provider_misconfigured` instead. Earlier releases answered most of these with `400`, or with a `401` that blamed the user.

- **Token lifetimes, verification lifetimes, cooldowns and the Argon2 budget have fixed ranges** — `auth_access_token_ttl_secs` and `auth_refresh_token_ttl_secs` take a whole number of seconds from 1 to 31536000 (365 days); the register activation, contact change, password reset, invitation and email login code lifetimes take 1 to 2592000 (30 days); the verification resend, password reset request and email login code resend cooldowns take 1 to 86400 (one day). The admin settings refuse anything else, and a stored value outside its range refuses startup and names the key, where earlier releases used the default. A running instance that loads such a value keeps its last valid one and logs a warning. `auth.password_hash_max_concurrency` takes 1 to 64. See the upgrade checklist.

- **Site split into a landing page and an `/app` app; old panel URLs no longer work** — The player and admin panel now lives under `/app/*`; every other path belongs to the landing side, which by default is the existing public entry page served at `/`. Routing is decided by the first path segment only: unknown `/app/*` routes return to `/app`; on the landing side, unmatched extensionless paths return to `/` in the default `builtin` mode (missing files such as `/missing.png` answer 404, and API and health paths are never part of the landing side), while `landing_mode = "disabled"` sends them to `/app`. Old panel URLs have no compatibility redirects to their new addresses, so bookmarks and links to `/account`, `/account/*`, `/admin/*`, `/login`, `/textures/*`, `/settings/security` and the like land on `/` (or `/app` when the landing page is disabled); their new homes are the same paths under `/app` (`/app/account`, `/app/admin/*`, `/app/login`, `/app/textures/*`, `/app/settings/security`, and so on); `/` itself still shows the public entry page. Links the server generates (password reset and invitation emails, contact verification, external-login returns and errors, Yggdrasil `meta.links.register`) now point at `/app/...`. Reset and invitation emails sent before upgrading still contain the old paths; request a new email after upgrading. API, Yggdrasil protocol and external-login callback URLs are unchanged, and `/` keeps answering `X-Authlib-Injector-API-Location` (now also for `HEAD`). The service worker that older releases registered at `/` is retired automatically by a self-unregistering `/sw.js`.

- **Texture schema and review addressing** — The consolidated, irreversible `m20261129_000001_texture_assets_and_blobs` migration moves object metadata into `minecraft_texture_blobs`, collection membership into `wardrobe_items`, and moderation history into `texture_library_rounds`, removing the absorbed texture columns. Startup upgrades retain the existing Forge migration lock; SQLite upgrades use a single writer connection, validate foreign keys before commit, and restore the original enforcement mode on success or failure. Back up the database and object store before upgrading; rollback requires restoring that backup. Review endpoints now address `/admin/texture-library/rounds/{round_id}/approve|reject|unpublish`; rebuild the panel and update clients. New uploads use immutable `{shard}/{hash}/{generation}.png` object keys; existing object keys remain readable.

- **Login and wardrobe API responses** — Clients must handle these status changes:
  - `POST /api/v1/auth/login`: a wrong password for a disabled or pending-activation account now returns `401 auth.credentials_failed`, like an unknown account. Only the correct password reveals `403 auth.user_disabled` / `auth.pending_activation`.
  - `POST /api/v1/auth/login` and Yggdrasil `POST /authserver/authenticate` can now return `429` with a `Retry-After` header while an identifier is in login failure backoff (`rate_limited` envelope on the web API, `TooManyRequestsException` on Yggdrasil).
  - Changing a wardrobe texture's model onto a texture/model combination the owner already collects returns `400 wardrobe.texture_duplicate`. (#91, #96)

- **Per-IP limit on credential and auth-flow endpoints** — The `rate_limit.auth` tier (burst 5, then one request per 2s per client IP by default) now actually guards web login, setup, registration and its resend, contact verification, password reset and change, invitations, email change and its resend, passkey login, the external-auth flow endpoints, and Yggdrasil `authenticate` and `signout`; it previously applied to no route. Over the limit these return `429` with `Retry-After` (`rate_limited` envelope on the web API, `TooManyRequestsException` on Yggdrasil). Yggdrasil `refresh`, `validate` and `invalidate` stay exempt, so launchers (HMCL, PCL) refreshing and validating tokens are never limited; the site session refresh is off this tier and carries the looser `api` tier (#122). The client IP honors `X-Forwarded-For` only from `network_trust.trusted_proxies`; deployments behind a reverse proxy must list it there, or every player shares the proxy's bucket. The limit runs before the captcha and the login failure backoff and follows `rate_limit.enabled`. Limiter state is now shared by all HTTP workers, which also makes the admin API's `write` tier apply per process instead of per worker. A `[rate_limit.*]` section that sets only one field now keeps that tier's default for the other (previously a missing `burst_size` became 60 and a missing `seconds_per_request` became 1 for every tier). Players behind one shared address (NAT, school, LAN event) share a bucket; raise `rate_limit.auth.burst_size` for such sites. (#119)

- **Per-IP `public` and `api` tiers are applied** — `rate_limit.public` (burst 30, then one request per second by default) now guards anonymous site reads: texture library browsing (`texture-library/tags`, `/textures`, `/textures/{id}`), `public/frontend-config`, `auth/check`, the captcha policy and challenge, and external-auth provider discovery. `rate_limit.api` (burst 120, then one per second) now guards the session-authenticated site API outside `/admin`: account, permissions, Minecraft profiles, wardrobe, library copy and report, `auth/me`, `auth/refresh`, `auth/logout`, profile and avatar, sessions, passkey management and external-auth links; the Yggdrasil texture upload/delete API (`PUT`/`DELETE /api/user/profile/{uuid}/{type}`) uses the same thresholds in its own bucket with `TooManyRequestsException`. Both tiers previously applied to no route. Each tier is one bucket per client IP shared by its routes and independent of the other tiers; every route carries at most one tier, and the limit runs before authentication. Over the limit these return `429` with `Retry-After`. Launcher and game-server traffic (metadata, `join`/`hasJoined`, profile and name lookups, `minecraftservices`, token refresh/validate/invalidate, texture bytes) and generated texture previews carry no tier, so a game server resolving many players from one address is never limited. Sites with many users behind one address should raise these tiers' `burst_size`. (#122)

- **Yggdrasil signature private key sealed at rest** — `yggdrasil_signature_private_key` is now stored only sealed with Forge's secret envelope under a new static master key, `[auth].signature_key_secret_key` (environment `ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY`). The first start generates the key and writes it back to `config.toml` through Forge's shared write-back (atomic, mode `0600`, never overwriting an existing value, never writing back a key the environment supplies); `jwt_secret` and `mfa_secret_key` are generated the same way, a new `config.toml` is private from the start, and `config.example.toml` no longer carries placeholder keys. Server startup refuses a missing or weak master key (shorter than 32 bytes, surrounding whitespace, fewer than 8 distinct characters, non-printable characters) with an error that names the setting and never the key. An existing plaintext key is sealed in place on the first start: the key pair does not change, so issued signatures keep verifying, and startup never generates a new key pair on its own. A sealed key the configured master key cannot open refuses startup. **Upgrade notes:** stop every instance before upgrading (older releases cannot read the sealed key); every instance needs the same master key; back the master key up together with the database, because a lost or replaced key makes the stored signature key unreadable (recovery is restoring the key, or clearing the row and restarting to generate a new key pair, after which launchers and servers must fetch the metadata again); a downgrade needs the pre-upgrade database backup. The admin API still refuses direct writes to the key and now also refuses a plaintext PEM; rotation stays the `rotate_yggdrasil_signature_key` action, which stores the new key sealed. (#102)

- **One credential check for every password path; backoff keyed by identifier and source** — Web login, Yggdrasil `authenticate` and `signout`, and the external-auth password link now all check passwords through Forge's `CredentialVerifier`, which replaces the product's backoff module and hand-written dummy hashes. The login failure backoff (from the third failure within 15 minutes, 2 s doubling to 60 s) is now keyed by the canonical identifier together with the client source (the IPv4 address, or the IPv6 /64, resolved through `network_trust.trusted_proxies` like the per-IP limiter): a source that keeps failing delays only itself and can no longer hold an account's owner out from elsewhere. All four paths share the buckets, so `signout` and the password link can now answer `429` with `Retry-After` too. Unknown accounts cost the same hash (made with the runtime hash policy) and back off the same way as existing ones, and account state is still revealed only to callers holding the password; `signout` now also answers an unknown account and an inactive one exactly like a wrong password. Backoff state from earlier releases is not carried over. (#117, #139)
- **Usernames and email addresses stored in their canonical form** — Usernames follow Forge's username policy (4 to 16 ASCII letters, digits, `_` and `-`), are stored lowercase, and match login identifiers in any letter case; email addresses are stored as Forge normalizes them (trimmed, NFC, ASCII letters lowercased, the domain UTS46-mapped). Migration `m20261209_000002_canonical_logins` (Forge's `CanonicalColumns`) rewrites `users.username`, `users.email`, `users.pending_email` and `user_invitations.email` to that form and, on MySQL, makes those columns byte-exact (`utf8mb4_0900_bin`); it is irreversible. **Upgrade notes:** the preflight `m20261128_000001_require_canonical_logins` checks the same columns before any schema change of this release and refuses the upgrade while a stored username or address does not parse (for example a username outside the policy, which external-auth provisioning and older releases could store) or two accounts share a username or address once canonical (possible on SQLite and PostgreSQL); its error lists up to 100 such rows by table, column and id (and how many more there are), with the SQL that fixes them. **On SQLite and PostgreSQL a refused upgrade is rolled back, so the old release still runs; on MySQL, Forge's new tables and, when upgrading from before v0.1.0-beta.2, earlier migrations stay applied, so fix the rows with the printed SQL and start the new release again, or restore the backup before going back.** Where the old release still runs: start it again, rename the listed accounts and correct their addresses in Admin → Users (`PATCH /api/v1/admin/users/{id}` with `username`, which applies the same rule), or run the printed SQL (`UPDATE users SET username = '<new username>' WHERE id = <id>`, `UPDATE users SET email = '<address>' WHERE id = <id>`, `UPDATE users SET pending_email = NULL WHERE id = <id>`, or `DELETE FROM user_invitations WHERE id = <id>`), then upgrade again. On MySQL these columns now compare byte for byte, so the admin user search still ignores letter case but no longer ignores accents in usernames and addresses (`é` no longer matches `e`). Upgrade all instances together. External-auth provisioning derives usernames with Forge's helpers. Yggdrasil profile-name login accepts only profile names that also fit the username policy: owners of 3-character profile names sign in by username or email.

- **Player names are unique ignoring letter case on every database** — Minecraft treats `Steve` and `steve` as one player. A player name that differs from an existing one only in letter case is now refused on every database (before, SQLite and PostgreSQL accepted it, and so did MySQL under a case-sensitive collation), and lookups by name (sign-in by player name, `POST /api/profiles/minecraft`, the admin profile filter) ignore letter case and return the stored spelling. A player can still change only the letter case of their own name. Migration `m20261209_000003_player_name_keys` adds `minecraft_profiles.name_key` (AsterForge's name key) with a unique index; `m20261128_000001_require_canonical_logins` refuses the upgrade first, renaming nothing, while two stored names differ only in case, listing up to 100 such groups (up to 20 profiles each) with any username and address conflicts. See the upgrade checklist. (#174)

- **Email ownership decided by the confirmed address; verification links on Forge tokens** — An email address belongs to an account only once it is confirmed: the unique index on `users.email` decides ownership, and a pending email change reserves nothing (migration `m20261209_000001_confirmed_email_ownership` drops the unique index on `users.pending_email`, which now only shows the address last asked for). Registration, admin creation and external-auth provisioning no longer check pending addresses, and no login, password reset or recovery resolves an account by one. Starting an email change answers the same whether or not the address is registered: a free address gets a confirmation link, an address another account owns gets the new `contact_change_address_in_use` notice and no link (its runtime template keys are `mail_template_contact_change_address_in_use_subject` and `mail_template_contact_change_address_in_use_html`). Confirming a change to an address another account confirmed first fails with `auth.email_exists` (the link redirects with `contact_verification=email-in-use`) and changes nothing. Activation, password reset and email change links are now Forge one-time verification tokens: the target address lives only in the server-side token, a newer request supersedes the older link, a link is bound to its purpose and used once. The same migration drops `contact_verification_tokens`: **links sent before the upgrade stop working**; request new ones. Expired links now answer exactly like invalid or used ones (`auth.contact_verification_invalid`, redirect `contact_verification=invalid`). Send cooldowns move to Forge as well and run from each send: an email change or its resend within the cooldown answers `429` with `Retry-After`; password reset and activation resend within their cooldowns answer as if sent. A new static master key, `[auth].verification_secret_key` (`ASTER__AUTH__VERIFICATION_SECRET_KEY`), keys the token and cooldown digests; it is generated on the first start like the other auth secrets, and startup refuses a missing or weak one. `database-migrate` copies the Forge token and cooldown tables instead of `contact_verification_tokens`. (#134)

### Changed

- **Config changes whose reload notification was lost still apply** — With config sync on, every instance now also compares its cached runtime configuration with the database about every 3 minutes and reloads what differs, so a change whose notification never arrived (the publishing instance stopped, every publish failed) applies within that time instead of at the next change or reconnect.

- **Explicit texture lifecycles** — Logical assets share reference-counted physical blobs; upload reservation, publication, and retryable cleanup are separate states, so a delayed cleanup cannot delete a re-uploaded generation. Asset deletion removes dependent records transactionally and invalidates cached projections even when commit confirmation is lost. Review dialogs retain the opened round identity, and reports target the publication that was actually reported rather than a later resubmission. Historical duplicate assets, profile bindings, labels, and moderation records survive migration. Offline database migration copies the new product tables in dependency order while retaining its exclusive target session.

- **Self-validating texture blob lookup** — A hit in the shared hash → blob lookup cache is now confirmed against the database (one indexed query) before it is served; a stale entry is dropped and refilled. A lost or racing invalidation now costs one extra read: a lookup that starts after a deletion commits no longer resolves to the deleted texture or a retired blob generation on any node sharing the cache (requests already validated before the commit may still complete). The content-addressed byte LRU is unchanged. AsterDrive's event-bus invalidation was evaluated and not adopted: `CommitEffects` already centralizes invalidation per transaction outcome (see `developer-docs/en/architecture/caching.md`). (#89)

- **Wardrobe entries are unique per owner and texture fingerprint** — Migration `m20261130_000001_wardrobe_item_fingerprints` adds `wardrobe_items.fingerprint` (`{type}:{model}:{hash}`) with a unique `(user_id, fingerprint)` index on SQLite, PostgreSQL, and MySQL. Existing duplicates are grandfathered, not merged: the entry with the lowest texture id keeps the fingerprint and the others keep working with a NULL fingerprint. The legacy-binding registration sweep now converts or rebinds under the owner lock through an insert-or-find-winner upsert, so scan order and concurrent uploads can no longer create a second entry, and an existing entry's display name is never overwritten. Changing a wardrobe texture's model onto one the owner already collects returns `400 wardrobe.texture_duplicate`. The migration is reversible. (#91)

- **Per-account login failure backoff** — Web login and Yggdrasil `authenticate` now back off per submitted identifier: from the third failure within 15 minutes, attempts are refused for 2s, doubling up to 60s, with `429` + `Retry-After` in each API's existing rate-limit shape. Unknown identifiers are counted exactly like wrong passwords; a correct password clears the count even when the account policy then rejects it (disabled, pending, banned); the captcha is checked before the backoff, blocked attempts neither count nor extend the block, and a successful login resets it. Yggdrasil `authenticate` now verifies the password before account state, so unknown, disabled, pending, and banned accounts take the same time to reject. Follows `rate_limit.enabled`; needs the memory or Redis cache. (#96)

- **Operator CLI builds** — Default builds, release binaries, and published images include `operations-cli`. A build with `--no-default-features --features server` keeps `serve`, `version`, and piped `hash-password` input. Masked terminal input requires `operations-cli`. (#70)

### Fixed

- **Token lifetime changes apply without a restart** — A change to `auth_access_token_ttl_secs` or `auth_refresh_token_ttl_secs` now reaches the next login or refresh: the token pair, the session's refresh expiry, `expires_in` and the cookie lifetimes all use the values read for that issuance. Tokens issued earlier keep their lifetime. (#175)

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
