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

## Login Failure Backoff

Password logins on `POST /api/v1/auth/login` and Yggdrasil `authserver/authenticate` share a per-identifier failure backoff (`services::auth::login_backoff`, AsterDrive's WebDAV model): from the third failure within 15 minutes, further attempts are refused for 2s, doubling per failure up to 60s. State lives in the shared cache (hashed, normalized identifier keys; cluster-wide with Redis), follows the static `rate_limit.enabled` switch, and does nothing with the noop cache.

- **Order.** Web login: IP limit (middleware) → captcha → backoff → credentials. Yggdrasil: per-username token bucket → request validation → backoff → credentials. The captcha comes first so that, when the login captcha is enabled, requests without a solved captcha can neither feed nor probe an account's backoff, and holding a real user in backoff costs one solved captcha per attempt. With the captcha off (the default) and on Yggdrasil, nothing but the IP and per-username buckets limits how cheaply an attacker can keep the backoff engaged; the 60s cap bounds what each failed attempt costs the owner.
- **No enumeration.** The key is the identifier as submitted, never the resolved account, and unknown identifiers are recorded exactly like wrong passwords, so known and unknown accounts produce identical status, body, and `Retry-After` sequences. A blocked attempt is rejected before any lookup or Argon2 work for both. Yggdrasil `authenticate` also verifies the password (or burns the dummy hash for unknown identifiers) before consulting account state, so disabled, pending, and banned accounts cost the same as wrong passwords. Consequence: a username and the account's email are counted separately — linking them would leak which email belongs to which username.
- **Only guesses count.** Unknown identifiers and wrong passwords are recorded; a correct password clears the count before account policy runs, so a disabled, pending, or banned owner is rejected as before but never pushed into a backoff that would outlive reactivation.
- **Bounded delay, not lockout-proof.** Blocked attempts are not counted and do not extend the block, the block is capped at 60s, failure slots expire on their own after 15 minutes, and a successful login clears them, so each failed attempt costs the owner at most one minute. An attacker who fails again each time a block ends can keep an identifier blocked for as long as they continue (about one request per minute); the login captcha raises that cost on the web login, Yggdrasil `authenticate` has only the per-username bucket. Keying the block by identifier *and* source, or exempting sources that recently authenticated, would close this but weakens spraying protection; it is a separate decision.
- **Response.** The web API answers like the IP limiter (`429`, `rate_limited`, `Retry-After`); Yggdrasil answers like its per-username limiter (`429 TooManyRequestsException`, `Retry-After`).

## Protocol Credentials

Yggdrasil tokens are a separate credential family (`yggdrasil_token` table, sha256-hashed access tokens, `selected_profile` binding). They are independent from site JWT sessions and are revoked by profile deletion, admin user deletion, bans (`yggdrasil_access`), and `invalidate`/`signout`.
