# Auth Model

## Identity Chain

Every request resolves through:

1. **JWT access token** (Forge `aster_forge_auth` session credential): claims carry `sub` (the account's public UUID, not the internal numeric id), `sid` (the Forge session id), `session_version` (the account generation fence), `token_type` (access/refresh), `restriction` (the password-change gate), and `jti` (refresh only).
2. **Session resolution** (`JwtAuth` in `src/api/middleware/auth.rs`): the request credential (the access cookie or a bearer token) is resolved to a session and account through Forge's browser session transport; unsafe methods on the cookie credential additionally require the trusted-source and double-submit CSRF checks (Forge's rules). `session_version` and `restriction` are checked in session verification and the product's per-request checks.
3. **Per-request lookups** (`services/auth/local::current_user` + `auth_request_user_info`): roles, operator scopes, and the email standing are **not** in the token; they are read from the database per request and assembled into `AuthUserInfo` (`src/services/auth/local/shared.rs`), so role and scope changes take effect immediately.

Refresh rotation runs inside Forge's session machinery: the refresh `jti` is checked against `auth_sessions.current_refresh_jti`, the previous jti is recorded (replay detection), and `last_seen` is bumped. `session_version` bumps invalidate every outstanding token (password change, admin disable, admin scope changes).

## Roles

`UserRole` (SeaORM active enum on `account_profiles.role` — the Yggdrasil role row above the Forge account): `Admin`, `Operator`, `User`.

- `Admin` — full backend access; protected from modification by other admins.
- `Operator` — admin access restricted to granted areas.
- `User` — player; only `/api/v1/me/*` and the Yggdrasil protocol surface.

## Operator Area Grants

Grants are stored as namespaced identifiers in `user_operator_scopes` (one row per grant; the `scope` column is a `PermissionId`):

```
com.astercosm.yggdrasil.permission.admin.{overview|users|profiles|texture_library|audit|tasks}
```

The builtin descriptor table `BUILTIN_DESCRIPTORS` (`crates/aster_yggdrasil_model/src/types/permission.rs`, six admin areas plus five player capabilities) is carried by the `PermissionRegistry`: every id is validated at construction and the admin UI renders entries from descriptors. Role/scope changes bump `session_version`, so outstanding tokens die immediately.

Enforcement is `RequireAdminOrScope` on each admin route group (`src/api/middleware/admin.rs`, constructed per area as `RequireAdminOrScope::new(permission::admin::TEXTURE_LIBRARY)`):

```rust
user.role.is_admin()
    || (user.role == UserRole::Operator && user.operator_scopes.contains(&scope))
```

Descriptor labels are backend-owned. Each descriptor's `label_i18n_key` must have a translation in `BUILTIN_PERMISSION_MESSAGES`, declared with `permission_message!`, and every locale must carry the default `en` key set; otherwise registry construction fails startup. `GET /api/v1/me/permissions/localizations?locale=` serves one locale's bundle. Resolution goes exact, then parent tag, then `en`, and the response carries a strong ETag. The panel installs the bundle into the `aster_permissions` i18n namespace and falls back to its static keys, then to the descriptor's English `label`. This follows AsterDrive's storage-connector localization.

## Player Capability Bans

`UserBanScope` values are player capability identifiers stored in `user_ban` rows with optional expiry:

```
com.astercosm.yggdrasil.capability.yggdrasil.{access|join}
com.astercosm.yggdrasil.capability.profile.manage
com.astercosm.yggdrasil.capability.texture.upload
com.astercosm.yggdrasil.capability.texture_library.interact
```

`services::user::ban` enforces deny rules at the capability use sites (Yggdrasil endpoints, texture upload, profile management, texture library). Bans apply to players; admin panel access is governed by the grants above — the two vocabularies never intersect (`permission.admin.*` vs `capability.*`).

## Password Handling

Hashing and verification run through `aster_forge_auth::PasswordHashRuntime` (bounded argon2 worker pool), built at startup by `src/runtime/accounts.rs`. Unknown identifiers at login burn the runtime's dummy hash so response timing does not reveal account existence. `must_change_password` maps to Forge `Restriction::MustChangePassword` on the token and is enforced again per request.

## Per-IP Rate Limit

The static `rate_limit.auth` tier (default: burst 5, one request refilled every 2s, i.e. 30 per minute sustained) is a per-client-IP token bucket installed as route middleware (`api::middleware::rate_limit::IpRateLimits`, built once in `AppState` so every HTTP worker shares the quota). The client IP is Forge's trusted-proxy-aware extraction: `X-Forwarded-For` is honored only when the direct peer is in `network_trust.trusted_proxies`; otherwise the peer address is the key. It follows `rate_limit.enabled`; rejections are `429` with `Retry-After`.

- **Site (`/api/v1`), one shared bucket, API envelope (`rate_limited`).** `auth/setup`, `auth/login`, `auth/register` and `auth/register/resend`, `auth/contact-verification/confirm`, `auth/password/reset/request` and `/confirm`, `PUT auth/password` (checks the current password), `auth/invitations/{token}` and `/accept`, `auth/email/change` and `/resend`, `auth/passkeys/login/start` and `/finish`, and under `auth/external-auth`: `email-verification/start` and `/confirm`, `link` and `link/decline`, `{kind}/{provider}/start` and `callback`. There is no MFA verification endpoint yet; one belongs on this tier when it lands.
- **Yggdrasil, its own `rate_limit.yggdrasil_auth` tier (default: burst 20, one request refilled every second), protocol body (`TooManyRequestsException`).** `authserver/authenticate` and `authserver/signout`, the two endpoints that take a password. Players behind one address (a school, a LAN event) add their accounts in launchers together, which the site's burst of 5 would refuse; the per-username attempt bucket below still follows `rate_limit.auth`, so a guess at one account is as slow as on the site.
- **Exempt from `auth`.** Yggdrasil `refresh`, `validate` and `invalidate`: they carry a server-issued random access token, so there is nothing to guess and no account-existence oracle, while launchers (HMCL, PCL) call `validate`/`refresh` on every launch and account switch, often for several accounts at once and from addresses shared behind NAT; a `429` there would block a game launch for a player with a valid session. The site `auth/refresh` (random refresh token, called whenever the access token expires, possibly from several tabs), `auth/logout`, `auth/check`, the captcha policy and challenge (the login they precede is limited), provider discovery, and session-authenticated management routes are also kept off the strict `auth` tier; they carry the looser `public` or `api` tier below.
- **Defaults and launchers.** With the token endpoints exempt, routine launcher traffic never touches the credential tiers; a launcher sends `authenticate` only when a player adds an account or a token can no longer be refreshed. The site tier's defaults therefore stay unchanged: five quick attempts, then one every 2s per address, is above what one person or launcher produces but well below password-guessing rates. The bucket is per address, not per player: players behind one NAT or carrier-grade NAT share it. The bucket admits `burst_size` requests at once and refills one every `seconds_per_request`, so with the defaults (5, 2s), assuming the bucket is full when the group starts and no other requests from that address arrive in between, a sixth sign-in is rejected with `429` only if it arrives within 2s of the first of the five, before the first refill; after that, one more is admitted every 2s. Earlier traffic from the address leaves the bucket partly drained, so a sixth request can still be rejected after the 2s mark. Sites with many players behind shared addresses (schools, LAN events, internet cafés) should raise `rate_limit.auth.burst_size`. A tier section that sets only one field keeps that tier's default for the other. Deployments behind a reverse proxy must list it in `network_trust.trusted_proxies`, or every player shares the proxy's bucket.

## Other Per-IP Tiers

The same `IpRateLimits` set holds three more tiers, each one bucket per client IP shared by its routes and independent of every other tier. Every route carries at most one tier, and the tier runs before authentication (`JwtAuth` or the handler's `current_user`), so an over-limit client is rejected before its credentials are inspected.

- **`rate_limit.public` (default burst 30, one per second), API envelope.** Anonymous site reads: `pub/texture-library/tags`, `pub/texture-library/textures` and `/textures/{id}`, `pub/frontend-config`, `auth/check`, `auth/captcha/policy` and `POST auth/captcha`, and `auth/external-auth/providers` and `/{kind}/providers`.
- **`rate_limit.api` (default burst 120, one per second), API envelope.** The session-authenticated site API: `me/**` (the account, permissions, profiles and wardrobe subtrees, plus `me/texture-reports`), `me/wardrobe/textures/{id}/copy`, `auth/me`, `auth/refresh`, `auth/logout`, `auth/profile/*`, `auth/sessions/*`, passkey listing, registration, rename and delete, `auth/external-auth/links/*`, and the admin API (`/api/v1/admin/*`), in the same bucket. One admin page loads several lists at once, so the admin API takes this tier's burst; it had a tighter tier of its own (`rate_limit.write`, burst 10) that a single page could drain.
- **Yggdrasil texture API, `rate_limit.api` thresholds in a separate bucket, protocol body.** `PUT`/`DELETE /api/user/profile/{uuid}/{texture_type}`: a launcher calls it only when the player changes a skin or cape, and an upload decodes and stores an image.
- **No tier.** The rest of the Yggdrasil surface (metadata, sessionserver `join`/`hasJoined`/`profile`, bulk name lookup, `minecraftservices`, `blockedservers`, texture bytes): game clients, launchers and game servers call it on every launch, join and player render, and a game server resolves every joining player and every visible skin from one address, so any per-IP budget sized for one person would reject normal play. Generated texture previews (`/api/v1/pub/texture-previews/*`) are content-addressed images the library and wardrobe grids request in bulk (one page shows more of them than the `public` burst); browsers revalidate them by `ETag`, and the render work behind a miss is bounded by the deduplicated preview task queue rather than by request rate.

## Login Failure Backoff

Password logins on `POST /api/v1/auth/login` and Yggdrasil `authserver/authenticate` share a per-identifier failure backoff (Forge's `aster_forge_auth::credentials` `LoginBackoff`, executed by `CredentialVerifier` at the credential-check entry; defaults: threshold 3, 15-minute window, 2s initial delay, 60s cap): from the third failure within 15 minutes, further attempts are refused for 2s, doubling per failure up to 60s. State lives in the shared cache (hashed, normalized identifier keys; cluster-wide with Redis), follows the static `rate_limit.enabled` switch, and does nothing with the noop cache.

- **Order.** Web login: IP limit (route middleware) → captcha → backoff → credentials. Yggdrasil `authenticate`: IP limit (route middleware) → per-username token bucket → request validation → backoff → credentials. A request the IP limit rejects never reaches the captcha or the backoff, so it neither counts as a failure nor extends a block. The captcha comes before the backoff so that, when the login captcha is enabled, requests without a solved captcha can neither feed nor probe an account's backoff, and holding a real user in backoff costs one solved captcha per attempt. With the captcha off (the default) and on Yggdrasil, nothing but the IP and per-username buckets limits how cheaply an attacker can keep the backoff engaged; the 60s cap bounds what each failed attempt costs the owner.
- **No enumeration.** The key is the identifier as submitted, never the resolved account, and unknown identifiers are recorded exactly like wrong passwords, so known and unknown accounts produce identical status, body, and `Retry-After` sequences. A blocked attempt is rejected before any lookup or Argon2 work for both. Yggdrasil `authenticate` also verifies the password (or burns the dummy hash for unknown identifiers) before consulting account state, so disabled, pending, and banned accounts cost the same as wrong passwords. Consequence: a username and the account's email are counted separately — linking them would leak which email belongs to which username.
- **Only guesses count.** Unknown identifiers and wrong passwords are recorded; a correct password clears the count before account policy runs, so a disabled, pending, or banned owner is rejected as before but never pushed into a backoff that would outlive reactivation.
- **Bounded delay, not lockout-proof.** Blocked attempts are not counted and do not extend the block, the block is capped at 60s, failure slots expire on their own after 15 minutes, and a successful login clears them, so each failed attempt costs the owner at most one minute. An attacker who fails again each time a block ends can keep an identifier blocked for as long as they continue (about one request per minute); the login captcha raises that cost on the web login, Yggdrasil `authenticate` has the IP and per-username buckets. Keying the block by identifier *and* source, or exempting sources that recently authenticated, would close this but weakens spraying protection; it is a separate decision.
- **Response.** The web API answers like the IP limiter (`429`, `rate_limited`, `Retry-After`); Yggdrasil answers like its per-username limiter (`429 TooManyRequestsException`, `Retry-After`).

## Protocol Credentials

A Yggdrasil launcher credential runs on Forge's account kernel: a launcher session is a Forge session (bearer access token) plus the product-side protocol extension row `yggdrasil_session_extras` (the client token sealed with `secrets.master_key`, the `selected_profile` binding, and the temporary-invalidation stamp left by renames). It shares one session store with the site JWT sessions and is revoked by profile deletion, admin user deletion, bans (`capability.yggdrasil.access`), and `invalidate`/`signout`.
