# Auth Model

## Identity Chain

Every request resolves through:

1. **JWT access token** (Forge `aster_forge_auth`): claims carry `sub` (stringified `users.id`), `sid` (session id), `session_version` (generation fence), `token_type` (access/refresh), `restriction` (password-change gate), and `jti` (refresh only).
2. **`AuthenticatedClaims`** (`src/services/auth_service/tokens.rs`): the product view over Forge claims — numeric `user_id`, `session_version`, `jti`, `password_change`, `token_type`. Roles and operator scopes are **not** in the token; they are read from the database per request, so scope and role changes take effect immediately.
3. **Database lookup**: `users.id` by `sub`; `session_version` compared against `users.session_version`; `restriction` must match `users.must_change_password` exactly.

Refresh rotation checks the refresh `jti` against `auth_sessions.current_refresh_jti`, records the previous jti (replay detection), and bumps `last_seen`. `session_version` bumps invalidate every outstanding token (password change, admin disable, admin scope changes).

## Roles

`UserRole` (SeaORM active enum on `users.role`): `Admin`, `Operator`, `User`.

- `Admin` — full backend access; protected from modification by other admins.
- `Operator` — admin access restricted to granted areas.
- `User` — player; only `/api/v1/account/*` and the Yggdrasil protocol surface.

## Operator Area Grants

`OperatorScope`-style grants are stored as namespaced identifiers in `user_operator_scopes` (one row per grant):

```
com.astercosm.yggdrasil.permission.admin.{overview|users|profiles|texture_library|audit|tasks|settings|external_auth}
```

Enforcement is `RequireAdminOrScope` on each admin route group (`src/api/middleware/admin.rs`):

```rust
user.role.is_admin()
    || (user.role == UserRole::Operator && user.operator_scopes.contains(&scope))
```

Planned migration (issue #13): the grants move from bare area names to the full namespaced ids above, carried by a `PermissionRegistry` (descriptor-first, modeled on the AsterACME `ProviderRegistry`) that validates ids at construction and lets the admin UI render unknown entries from descriptors. Role/scope changes bump `session_version`, so outstanding tokens die immediately.

Descriptor labels are backend-owned. Each descriptor's `label_i18n_key` must have a translation in `BUILTIN_PERMISSION_MESSAGES`, declared with `permission_message!`, and every locale must carry the default `en` key set; otherwise registry construction fails startup. `GET /api/v1/permissions/localizations?locale=` serves one locale's bundle. Resolution goes exact, then parent tag, then `en`, and the response carries a strong ETag. The panel installs the bundle into the `aster_permissions` i18n namespace and falls back to its static keys, then to the descriptor's English `label`. This follows AsterDrive's storage-connector localization.

## Player Capability Bans

`UserBanScope` values are player capability identifiers stored in `user_ban` rows with optional expiry:

```
com.astercosm.yggdrasil.capability.yggdrasil.{access|join}
com.astercosm.yggdrasil.capability.profile.manage
com.astercosm.yggdrasil.capability.texture.upload
com.astercosm.yggdrasil.capability.texture_library.interact
```

`ban_service` enforces deny rules at the capability use sites (Yggdrasil endpoints, texture upload, profile management, texture library). Bans apply to players; admin panel access is governed by the grants above — the two vocabularies never intersect (`permission.admin.*` vs `capability.*`).

## Password Handling

Hashing and verification run through `aster_forge_auth::PasswordHashRuntime` (bounded argon2 worker pool) hosted in `RuntimeConfig::AuthRuntimes`. Unknown identifiers at login burn the runtime's dummy hash so response timing does not reveal account existence. `must_change_password` maps to Forge `Restriction::MustChangePassword` on the token and is enforced again per request in `current_user`.

## Per-IP Rate Limit

The static `rate_limit.auth` tier (default: burst 5, one request refilled every 2s, i.e. 30 per minute sustained) is a per-client-IP token bucket installed as route middleware (`api::middleware::rate_limit::IpRateLimits`, built once in `AppState` so every HTTP worker shares the quota). The client IP is Forge's trusted-proxy-aware extraction: `X-Forwarded-For` is honored only when the direct peer is in `network_trust.trusted_proxies`; otherwise the peer address is the key. It follows `rate_limit.enabled`; rejections are `429` with `Retry-After`.

- **Site (`/api/v1`), one shared bucket, API envelope (`rate_limited`).** `auth/setup`, `auth/login`, `auth/register` and `auth/register/resend`, `auth/contact-verification/confirm`, `auth/password/reset/request` and `/confirm`, `PUT auth/password` (checks the current password), `auth/invitations/{token}` and `/accept`, `auth/email/change` and `/resend`, `auth/passkeys/login/start` and `/finish`, and under `auth/external-auth`: `email-verification/start` and `/confirm`, `password-link`, `{kind}/{provider}/start` and `/callback`. There is no MFA verification endpoint yet; one belongs on this tier when it lands.
- **Yggdrasil, a separate bucket with the same thresholds, protocol body (`TooManyRequestsException`).** `authserver/authenticate` and `authserver/signout`, the two endpoints that take a password.
- **Exempt from `auth`.** Yggdrasil `refresh`, `validate` and `invalidate`: they carry a server-issued random access token, so there is nothing to guess and no account-existence oracle, while launchers (HMCL, PCL) call `validate`/`refresh` on every launch and account switch, often for several accounts at once and from addresses shared behind NAT; a `429` there would block a game launch for a player with a valid session. The site `auth/refresh` (random refresh token, called whenever the access token expires, possibly from several tabs), `auth/logout`, `auth/check`, the captcha policy and challenge (the login they precede is limited), provider discovery, and session-authenticated management routes are also kept off the strict `auth` tier; they carry the looser `public` or `api` tier below.
- **Defaults and launchers.** With the token endpoints exempt, routine launcher traffic never touches the tier; a launcher sends `authenticate` only when a player adds an account or a token can no longer be refreshed. The defaults therefore stay unchanged: five quick attempts, then one every 2s per address, is above what one person or launcher produces but well below password-guessing rates. The bucket is per address, not per player: players behind one NAT or carrier-grade NAT share it. The bucket admits `burst_size` requests at once and refills one every `seconds_per_request`, so with the defaults (5, 2s), assuming the bucket is full when the group starts and no other requests from that address arrive in between, a sixth sign-in is rejected with `429` only if it arrives within 2s of the first of the five, before the first refill; after that, one more is admitted every 2s. Earlier traffic from the address leaves the bucket partly drained, so a sixth request can still be rejected after the 2s mark. Sites with many players behind shared addresses (schools, LAN events, internet cafés) should raise `rate_limit.auth.burst_size`. A tier section that sets only one field keeps that tier's default for the other. Deployments behind a reverse proxy must list it in `network_trust.trusted_proxies`, or every player shares the proxy's bucket.

## Other Per-IP Tiers

The same `IpRateLimits` set holds three more tiers, each one bucket per client IP shared by its routes and independent of every other tier. Every route carries at most one tier, and the tier runs before authentication (`JwtAuth` or the handler's `current_user`), so an over-limit client is rejected before its credentials are inspected.

- **`rate_limit.public` (default burst 30, one per second), API envelope.** Anonymous site reads: `texture-library/tags`, `texture-library/textures` and `/textures/{id}`, `public/frontend-config`, `auth/check`, `auth/captcha/policy` and `POST auth/captcha`, and `auth/external-auth/providers` and `/{kind}/providers`.
- **`rate_limit.api` (default burst 120, one per second), API envelope.** The session-authenticated site API outside `/admin`: `account/*`, `permissions/*`, `profiles/*`, `wardrobe/*`, `texture-library/textures/{id}/copy` and `/reports`, `auth/me`, `auth/refresh`, `auth/logout`, `auth/profile/*`, `auth/sessions/*`, passkey listing, registration, rename and delete, and `auth/external-auth/links/*`.
- **Yggdrasil texture API, `rate_limit.api` thresholds in a separate bucket, protocol body.** `PUT`/`DELETE /api/user/profile/{uuid}/{texture_type}`: a launcher calls it only when the player changes a skin or cape, and an upload decodes and stores an image.
- **`rate_limit.write`.** The admin API (`/api/v1/admin/*`).
- **No tier.** The rest of the Yggdrasil surface (metadata, sessionserver `join`/`hasJoined`/`profile`, bulk name lookup, `minecraftservices`, `blockedservers`, texture bytes): game clients, launchers and game servers call it on every launch, join and player render, and a game server resolves every joining player and every visible skin from one address, so any per-IP budget sized for one person would reject normal play. Generated texture previews (`/api/v1/texture-previews/*`) are content-addressed images the library and wardrobe grids request in bulk (one page shows more of them than the `public` burst); browsers revalidate them by `ETag`, and the render work behind a miss is bounded by the deduplicated preview task queue rather than by request rate.

## Login Failure Backoff

Password logins on `POST /api/v1/auth/login` and Yggdrasil `authserver/authenticate` share a per-identifier failure backoff (`services::auth::login_backoff`, AsterDrive's WebDAV model): from the third failure within 15 minutes, further attempts are refused for 2s, doubling per failure up to 60s. State lives in the shared cache (hashed, normalized identifier keys; cluster-wide with Redis), follows the static `rate_limit.enabled` switch, and does nothing with the noop cache.

- **Order.** Web login: IP limit (route middleware) → captcha → backoff → credentials. Yggdrasil `authenticate`: IP limit (route middleware) → per-username token bucket → request validation → backoff → credentials. A request the IP limit rejects never reaches the captcha or the backoff, so it neither counts as a failure nor extends a block. The captcha comes before the backoff so that, when the login captcha is enabled, requests without a solved captcha can neither feed nor probe an account's backoff, and holding a real user in backoff costs one solved captcha per attempt. With the captcha off (the default) and on Yggdrasil, nothing but the IP and per-username buckets limits how cheaply an attacker can keep the backoff engaged; the 60s cap bounds what each failed attempt costs the owner.
- **No enumeration.** The key is the identifier as submitted, never the resolved account, and unknown identifiers are recorded exactly like wrong passwords, so known and unknown accounts produce identical status, body, and `Retry-After` sequences. A blocked attempt is rejected before any lookup or Argon2 work for both. Yggdrasil `authenticate` also verifies the password (or burns the dummy hash for unknown identifiers) before consulting account state, so disabled, pending, and banned accounts cost the same as wrong passwords. Consequence: a username and the account's email are counted separately — linking them would leak which email belongs to which username.
- **Only guesses count.** Unknown identifiers and wrong passwords are recorded; a correct password clears the count before account policy runs, so a disabled, pending, or banned owner is rejected as before but never pushed into a backoff that would outlive reactivation.
- **Bounded delay, not lockout-proof.** Blocked attempts are not counted and do not extend the block, the block is capped at 60s, failure slots expire on their own after 15 minutes, and a successful login clears them, so each failed attempt costs the owner at most one minute. An attacker who fails again each time a block ends can keep an identifier blocked for as long as they continue (about one request per minute); the login captcha raises that cost on the web login, Yggdrasil `authenticate` has the IP and per-username buckets. Keying the block by identifier *and* source, or exempting sources that recently authenticated, would close this but weakens spraying protection; it is a separate decision.
- **Response.** The web API answers like the IP limiter (`429`, `rate_limited`, `Retry-After`); Yggdrasil answers like its per-username limiter (`429 TooManyRequestsException`, `Retry-After`).

## External-Auth Recovery

An external sign-in that cannot resolve to an account (no usable email claim, or no automatic link or provisioning) becomes a recovery flow: verify an email, or link an existing account by its password. Code: `src/services/auth/external/{binding,verification,password_link}.rs`.

- **Browser binding.** The callback response sets `aster_external_recovery_<flow token hash>` (HttpOnly, `SameSite=Lax` so the mailed link's top-level navigation carries it, Secure per `auth_cookie_secure`, path `/api/v1/auth/external-auth`, 30 minutes) holding a random proof; the flow row keeps only `browser_binding_hash`. Start, confirm and password link compare the proof's hash in constant time. Rows without a binding (from before migration `m20261208_000010`) are refused.
- **Start** answers the same for every address the provider's domain policy allows. Account state and the registration setting are applied at confirm. Mail volume: after a mail to an address, another one to it within `auth_contact_verification_resend_cooldown_secs` is skipped silently, and the same external identity asking again within it gets `429`. The checks read earlier requests and are not serialized, so requests that arrive together can each send once; the per-IP `auth` tier bounds that burst.
- **Confirm** for an address without an account consumes the flow, then locks the provider (still enabled, domain still allowed) and provisions the account, all in one transaction. For an address of an existing account it links nothing: the flow gets a new flow token (same proof) and the panel shows `external_auth=link_pending`, which only password link completes.
- **Password link** verifies the password, then in one transaction locks the account (status, verified email and `session_version` unchanged), the flow (unconsumed, unexpired, same binding) and the provider (enabled, allowed domain), checks that a confirmed address still belongs to this account and that no other account owns the identity, links, consumes the flow with a guarded update and inserts the session. A replay or a concurrent second completion fails and rolls back. Passkey sign-in does not complete a pending link: it carries no flow, and the binding cookie is scoped to the external-auth routes.

## Protocol Credentials

Yggdrasil tokens are a separate credential family (`yggdrasil_token` table, sha256-hashed access tokens, `selected_profile` binding). They are independent from site JWT sessions and are revoked by profile deletion, admin user deletion, bans (`yggdrasil_access`), and `invalidate`/`signout`.
