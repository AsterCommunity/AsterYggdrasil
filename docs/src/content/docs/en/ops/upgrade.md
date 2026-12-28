---
title: "Upgrade and Version Migration"
description: "AsterYggdrasil upgrade and version migration: pre-upgrade backups, Docker and systemd upgrade steps, the beta.3 account-kernel migration checklist, post-upgrade verification, and rollback."
---

This page covers AsterYggdrasil version upgrades: what to back up before upgrading, how Docker and systemd upgrades run, the migration checklist for upgrading from beta.2 or earlier, how to verify afterwards, and how to roll back. Find your deployment shape and version below.

:::caution[Back up before upgrading]
An upgrade may contain database migrations and config migrations; the beta.3 account-kernel migration cannot be rolled back — recovery means restoring your backup. Before upgrading, back up the database, `config.toml`, and object storage as one set; the steps are in [Backup and Restore](/en/ops/backup/).
:::

## Before you upgrade

Whichever deployment shape you run:

1. **Read the [changelog](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CHANGELOG.md) section for the version** — focus on the Changed / Removed / Deprecated entries.
2. **Take a full backup** — the database, `config.toml` (with `secrets.master_key`), and object storage as one set, see [Backup and Restore](/en/ops/backup/).
3. **Plan a maintenance window** — stop every instance before upgrading; rolling upgrades are not supported. Upgrade cluster instances in the same window so versions do not mix. Mails that are being sent when the old version stops are dropped, not retried.
4. **Run the whole upgrade once in a test environment** before touching production.

## Docker upgrade

The most common and simplest case. For an instance pinned to a version tag or digest, an upgrade is a deliberate digest change:

```bash
docker pull ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
docker inspect --format '{{index .RepoDigests 0}}' ghcr.io/astercommunity/asteryggdrasil:v0.1.0-beta.3
# point the compose image at the new tag or digest, then:
docker compose up -d
docker compose logs -f asteryggdrasil
```

Instances following `edge` just run `docker compose pull && docker compose up -d`. Tag classes, digest pinning, and cosign verification are in [Docker Deployment](/en/deploy/docker/#choosing-an-image-tag). The startup log shows the migration phase; confirm there are no migration errors and the service is listening before sending traffic again.

## systemd / binary upgrade

```bash
# 1. Stop the service
sudo systemctl stop asteryggdrasil

# 2. Back up the current binary (in case a rollback is needed)
sudo cp /usr/local/bin/aster_yggdrasil /usr/local/bin/aster_yggdrasil.bak

# 3. Replace the binary
sudo install -m 0755 ./aster_yggdrasil /usr/local/bin/aster_yggdrasil

# 4. Start
sudo systemctl start asteryggdrasil

# 5. Read the logs; confirm the migrations finished
sudo journalctl -u asteryggdrasil -f
```

Schema migrations run automatically at startup; a migration error fails the start, match it against [Troubleshooting](/en/ops/troubleshooting/). The unit walkthrough and `TimeoutStopSec` are in [Single-Instance systemd](/en/deploy/systemd/).

## Pages and server ship in one program

The site frontend, the admin panel, and the server are compiled into the same binary. A normal upgrade swaps one image or binary, and pages and server update together — no separate static deployment. If you replaced the built-in pages with a [custom frontend](/en/admin/custom-frontend/), keep pages and server on the same version across upgrades — mixing them produces the half-updated "old pages, new server" state. When pages look wrong after an upgrade, confirm the service is on the expected version first, then force-refresh the browser cache.

## Upgrading from beta.2 or earlier to beta.3

beta.3 is the first release running on the Forge account kernel: accounts, sessions, mail, audit, configuration and background tasks move onto AsterForge's shared tables, and the first start migrates the database in place. This is not an upgrade you finish by swapping the image and restarting: the migration cannot be rolled back, a rollback means restoring your backup, everyone signs in again in the panel and in every launcher, and activation, reset and email-change links mailed before the upgrade stop working. Read this section end to end and confirm every item under the checklist before you touch anything.

> **AsterForge dependency.** This release depends on AsterForge through a git commit and switches back to crates.io once AsterForge 0.1.0-beta.1 is published. That changes nothing in the steps below. Upgrade production instances only with a published release; builds from the development branch are for testing.

### The pre-upgrade checklist

1. **Stop every instance.** Rolling upgrades are not supported. Plan a maintenance window: mails that are being sent when the old version stops are dropped, not retried.
2. **Back up the database and the object store.** The migrations cannot be rolled back; a rollback means restoring the backup.
3. **Check for usernames that differ only in case.** Usernames become lowercase. If two accounts would collide (`Steve` and `steve`), the upgrade refuses to start, lists every group and changes nothing. Rename one of each pair with the old version first.
4. **Check for player names (Minecraft profile names) that differ only in case.** Player names are unique ignoring case from this release on. If two profiles' names differ only in case (`Steve` and `steve`), the upgrade refuses to start: the error lists every group with the profiles' ids and names, together with the username conflicts, changes nothing and renames nothing. Find them in advance, with each profile's owner (`user_id`): `SELECT id, user_id, name FROM minecraft_profiles WHERE LOWER(name) IN (SELECT LOWER(name) FROM minecraft_profiles GROUP BY LOWER(name) HAVING COUNT(*) > 1) ORDER BY LOWER(name), id;` Rename every profile of each group but one, then upgrade: in the old version's admin panel, or with `UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;` (3 to 16 ASCII letters, digits or `_`, unique ignoring case). If the upgrade was refused, the accounts and profiles to rename are printed to stderr, not to the log (`docker logs` or the service manager's journal shows them); rename them with a database client, because the old version may not read the `config.toml` this start completed.
5. **Check the master keys.** A master key with leading or trailing whitespace is refused at startup. Remove the whitespace from the key (and from the environment variable that sets it).
6. **Check stored settings against the new bounds** (below). A stored value outside its range refuses the startup, naming the key.
7. **Remove `ASTER__CONFIG_SYNC__TOPIC`** from the environment: the configuration reload topic is no longer a setting, and the variable is refused.
8. **Plan for the new master key, `[secrets] master_key`.** The first start generates it and saves it in `config.toml` (unless the environment sets it, `ASTER__SECRETS__MASTER_KEY`). Back it up with the database: every instance that shares the database needs the same key. The SMTP password, the Yggdrasil signing key and the external sign-in providers' client secrets are stored encrypted with it; the first start encrypts the existing values. Losing the key means entering the SMTP password and the client secrets again and rotating the signing key (launchers then fetch the new public key from the metadata); a start with another key is refused, naming `secrets.master_key`. `database-migrate` needs the same key, as `--master-key` (or `ASTER_CLI_MASTER_KEY`).
9. **Check the secrets for sample values.** If `auth.jwt_secret` or `secrets.master_key`, in `config.toml` or set by `ASTER__AUTH__JWT_SECRET` or `ASTER__SECRETS__MASTER_KEY`, still has a sample value shipped in `config.example.toml`, the startup is refused. Remove the value (or unset the variable) and the next start generates a random one and writes it to `config.toml`. With several instances, give every instance the same value.
10. **`auth.mfa_secret_key` is removed automatically; nothing to do.** No feature ever read this key. The next start removes it from `config.toml` (the previous file is kept as `config.toml.bak-*`). An environment variable that still sets it (`ASTER__AUTH__MFA_SECRET_KEY`) refuses the startup; unset it.
11. **Register the new external sign-in callback URL.** Every provider now comes back to one callback, `https://<public origin>/api/v1/auth/external-auth/callback`, instead of `/api/v1/auth/external-auth/{kind}/{provider}/callback`. Before upgrading, add it to the redirect URIs of every OIDC/OAuth2 client registered at the identity providers (once per public site URL origin users sign in on); remove the old per-provider URIs after the upgrade. The old callback path answers 404.

If anything here feels uncertain, run the whole upgrade once against a backup copy in a test environment before touching production.

### What changes for users

- **Everyone signs in again**, in the panel and in every launcher. Earlier panel sessions and launcher tokens no longer work.
- **The panel lives under `/app`; old panel URLs stop working.** Panel pages are now at `/app/*` (`/app/account`, `/app/admin/users`, …), and every other path belongs to the landing side; bookmarks and links to `/account`, `/admin/*`, `/login` and the like no longer work and are not redirected. The public texture library stays at `/textures`.
- **Pending links are void.** Activation, password reset and email change links mailed before the upgrade stop working, and the activation, reset and email change mails not sent yet when you upgrade are dropped at the upgrade; users request them again. A pending email change is dropped: change the address again. An account still awaiting activation asks for a new activation mail.
- **Unaccepted invitations are voided on upgrade.** Their unsent mails are dropped too. Administrators re-send them.
- **Invitations are mailed only.** The invitation link goes to the invited address and nowhere else; the admin panel no longer shows a link to copy. Without mail delivery (`mail.not_configured`) or `public_site_url` (`config.public_site_url_required`), inviting is refused: configure both before inviting.
- **Invited accounts start with a proven address.** Only the mail to the address carried the link, so accepting it proves the address.
- **Mailed links need the public site URL.** Activation, reset, email change and invitation links point at the configured `public_site_url` the request names, with their secret in the URL's fragment (`#token=…`). Without `public_site_url`, these flows answer `500 config.public_site_url_required`.
- **External sign-ins in progress restart.**
- **Usernames are lowercase.** `CarolCrafts` and `carolcrafts` are the same name; both sign in.
- **Player names ignore case.** `Steve` and `steve` are one player: a name that differs only in case can no longer be created or taken by a rename, and lookups by name and sign-in by player name ignore case; the player's own spelling is still shown.
- **Activation takes the password.** The activation link opens a page that asks for the account's password and signs in.
- **Registration hides taken addresses.** With activation on, registering with an address that already has an account answers "check your mail" like any other registration; the owner of that address gets a notice instead of a link. With activation off, a taken name or address is answered as such.
- **A password reset signs you in to review your access.** If the address was never confirmed, the reset also removes the account's passkeys, linked sign-ins and launcher sessions; the reset page says so before the new password is set. Finishing the review (one button) signs out every other session of the account, launchers included, and cancels sign-ins waiting for a second step; this session continues.
- **Confirming an email change needs a signed-in session.** The link opens a page that asks you to sign in (if you are not) and to confirm; the panel no longer shows which address a pending change goes to, but settings can resend or cancel it.
- **Changing your own password keeps this session**: every other session ends.
- **Adding a passkey needs a recent sign-in**, within the last 10 minutes; otherwise sign in again first.
- **The devices list shows live sessions only.** Signed-out and expired sessions no longer appear.
- **Sign-in refusals are one answer.** A wrong password, an unknown account, a disabled account and one awaiting activation all answer "invalid credentials".
- **Login backoff counts per account name and client source.** Repeated failures from one source (one IPv4 address, or one IPv6 /64) no longer slow down sign-ins from other sources. The per-username limit in front of the launcher `authenticate` still applies across sources.
- **Legacy password hashes are upgraded** at the next sign-in.
- **Without mail delivery, mail-only actions are not offered.** While no SMTP host and from address are configured, or no `public_site_url` for a mailed link to point at, the sign-in page has no "forgot password" link, the reset page says a reset by mail is unavailable (ask an administrator for a temporary password), and account settings hide the email change (cancelling a change started earlier stays).
- **Captcha images look different.** Captcha challenges render with the rewritten captcha-rs 1.x engine (a multi-font pool and new interference and wave effects); answering and validating them is unchanged.

### What changes for administrators

- **Settings that only work through mail need mail delivery.** Turning on registration activation (`auth_register_activation_enabled`) or email sign-in codes (`auth_email_code_login_enabled`) is refused until mail delivery is configured (`mail_smtp_host` and `mail_from_address`), and clearing either mail setting is refused while one of those switches is on; the error names the setting to change first.
- **Such a switch stored on without mail delivery is turned off by the upgrade**, with a warning in the server log naming it. In that state it never worked: activation mails were never sent and new accounts stayed awaiting activation. Accounts already awaiting activation are recovered from the admin user page with **Activate account**, which accepts their address without a mail and lets them sign in.
- **The first account is no longer special.** Administrators manage each other; only the last active administrator cannot be disabled, demoted or deleted.
- **Operators administer ordinary users only.** An operator with the users permission can change, disable, delete, sign out and ban ordinary users, and create and invite them; it can't change an administrator, another operator or its own account through the admin API, can't change anyone's role or permissions, and can't create an administrator or an operator (these answer `403`). The same rule covers what an account owns (Minecraft profiles, profile textures, library textures): the routes to an administrator's or an operator's resources answer `403`. Operators no longer hold the settings scope: settings and the session forward servers are admin-only, and the upgrade removes the scope from the operators that held it (their other permissions stay).
- **Deleting a user is two steps.** The account's sessions, launcher sessions, passkeys and linked sign-ins end at once and its name is free; a background task (the account purge, `com.astercosm.forge.auth.account_purge`, in the task list) then removes its Minecraft profiles, textures and avatar.
- **Administrative changes are audited by the account kernel**, with the administrator as actor, in the same transaction as the change.
- **External sign-in:**
  - accounts are never linked automatically by email address; a taken address answers "sign in and link";
  - `auto_provision_enabled` becomes the account creation mode (`true` → immediate, `false` → after the mail is confirmed); `auto_link_verified_email_enabled` is removed;
  - a trusted Microsoft tenant is stored as its tenant UUID; enable the `xms_edov` optional claim in the app registration;
  - provider routes are admin-only: operators lose the external-auth provider scope;
  - provider client secrets are stored encrypted.
  - every provider has the same callback URL, `/api/v1/auth/external-auth/callback` under the public site URL; the provider list and the provider's page show it, and the admin API answers it as `callback_url` (`null` while no public site URL is configured).
  - an external sign-in provider whose stored options are corrupt refuses sign-in until an administrator fixes it: the provider list marks its options as unreadable, and saving the provider's options again repairs it.
- **The users list shows each account's email standing** (awaiting activation, unchecked, assumed, confirmed) instead of a count of active sessions.
- **Administrators can assert or withdraw an address's proof.** The user detail page offers `prove` and `unprove` next to the standing badge: proving asserts the address is owner-controlled from any standing (an account awaiting activation signs in at once), unproving withdraws it — the account falls back to unchecked, every session and outstanding reset and email-change link ends, and sign-in stays open (locking the account out is a disable, not an unprove). The initial administrator's proof can be asserted but never withdrawn (`403 auth.initial_admin_email_standing_blocked`).
- **An administrator's address move drops a pending email change.** When an administrator writes another address (`PATCH /api/v1/admin/users/{id}` with `email`) while a change is pending, the change and its link are void: confirming answers `400 auth.link_not_valid`, resending answers `404 auth.email_change_not_pending`, and the account keeps the administrator's address; the user signs in again and starts a new change.
- **Mail audit entries carry `details.correlation_id`.**
- **Permanent mail failures are not retried.** A mail the SMTP server refuses permanently (a 5xx reply other than an authentication failure), or one with an unparsable recipient, fails on its first attempt.
- **The admin overview counts temporarily invalid launcher tokens as active.** A launcher token that is temporarily invalid after a profile rename is still a live session, so the active launcher token count includes it.
- **Database errors no longer show driver text** in responses.
- **API clients:** new error codes `auth.access_review_required`, `auth.access_review_not_due`, `auth.recent_sign_in_required`, `auth.sign_in_again`, `auth.link_not_valid`, `auth.email_change_limited`; resending an email change with none pending answers `404 auth.email_change_not_pending`; an administrator's `must_change_password: false` clears a required password change; `POST /api/v1/auth/logout` no longer reads a request body; the activation link is `POST /api/v1/auth/register/activate` (with the password), the email change is confirmed with `POST /api/v1/auth/email/change/confirm` and cancelled with `DELETE /api/v1/auth/email/change`, a reset link is checked with `GET /api/v1/auth/password/reset/preview`, and the access review after a reset is finished with `POST /api/v1/auth/access-review/finish` (when no review is due it answers HTTP 409 `auth.access_review_not_due` and changes no cookie: clients just continue); `GET /api/v1/auth/contact-verification/confirm` is removed.
- **`config.toml` is rewritten** on the first start into the new layout; the previous file is kept as `config.toml.bak-*`. The `[rate_limit.write]` section is removed: the admin API now takes the `[rate_limit.api]` tier. A configuration that still names the old `[texture_storage]` section is refused (the rename announced in v0.1.0-alpha.6; the compatibility alias is gone): rename the section to `[object_storage]`.

### Setting bounds

| Setting | Range |
|---|---|
| Access and refresh token lifetimes | up to 365 days |
| Link lifetimes (password reset, email change, invitation, email code) | up to 30 days |
| **Activation link lifetime** (`auth_register_activation_ttl_secs`) | **10 minutes to 30 days**; a change applies to the next registration |
| Cooldowns | up to 1 day |
| CAPTCHA lifetime | up to 1 hour |
| Audit retention (`audit_log_retention_days`) | up to 36500 days; `0` keeps forever |
| Mail outbox retention (`mail_outbox_retention_days`) | up to 36500 days; `0` keeps forever |
| Task retention (`task_retention_days`, was `task_retention_hours`) | whole days; `0` keeps forever |
| Maintenance interval (`maintenance_cleanup_interval_secs`) | 60 seconds to 1 day |

An out-of-range stored value refuses the startup, naming the key, except where the upgrade converts it first (see the CHANGELOG's maintenance-settings entry): the maintenance interval is clamped into its range (3600 for an unreadable value), the audit retention keeps what earlier releases ran (90 days for `0`, negative or non-integer), and task retention hours become whole days rounded up.

Invalid `network_trust.trusted_proxies` entries and rate-limit tiers that cannot be represented refuse the startup. With Redis as the cache, the eviction policy is checked at startup.

### After the upgrade, verify

Work through this checklist once the upgrade is done:

1. Sign in again as an administrator and check the settings page.
2. Back up `config.toml` (it now holds `[secrets] master_key`) together with the database.
3. **Set the public site URL** (`public_site_url`) if it is empty. Until then, registration activation, password reset and the like return a config error (`config.public_site_url_required`), and the server log shows an ERROR at startup naming the setting that needs it. The settings page refuses to turn on activation, or to clear the URL while activation is on.
4. Re-send the invitations that were not accepted yet (they were voided).
5. Sign in again with a real launcher: the old tokens are all void, so this one sign-in confirms both the metadata fetch and texture loading.
6. Tell users to sign in again in their launchers.

## After any upgrade, verify

Whatever version you upgraded to, work through this checklist:

1. `/health` returns 200.
2. `/health/ready` returns 200.
3. The admin console opens normally.
4. A real launcher signs in once, joins a test server once, and the skin loads.
5. `Admin -> Tasks` shows no continuously failing tasks.

These checks are not ceremony — they are how you reassure yourself that the upgrade did not break some corner of the product. For odd behaviour without errors, follow [Troubleshooting](/en/ops/troubleshooting/).

## When an upgrade fails

By failure stage:

### Startup is refused

Read the error and the key it names in the log. Unsupported database versions, missing cluster dependencies, key problems, saved settings out of range, and case conflicts each have their own handling — match them under "The service won't start" in [Troubleshooting](/en/ops/troubleshooting/); the beta.3 case-conflict handling is in [the pre-upgrade checklist](#the-pre-upgrade-checklist) above.

### A feature "disappeared"

Usually it moved or was renamed, not removed. Read the [changelog](https://github.com/AsterCommunity/AsterYggdrasil/blob/master/CHANGELOG.md) section for the version first; if the changelog does not mention it, open an issue.

### Odd behaviour without errors

Follow [Troubleshooting](/en/ops/troubleshooting/).

## Rollback

:::danger[The safe rollback is restoring the backup]
Once the new version has run schema migrations, swapping straight back to the old binary usually fails to start (the old build rejects the new schema) — or worse, starts but silently truncates data. The beta.3 account-kernel migration cannot be rolled back.
:::

Rollback steps:

1. Stop the service
2. Restore `config.toml`, the database, and object storage to the pre-upgrade point in time from backup
3. Swap back to the old image or binary
4. Start and confirm the state with the verification in [Backup and Restore](/en/ops/backup/#restore-order)
