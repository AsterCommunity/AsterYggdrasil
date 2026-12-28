---
title: "Auth Keys and Master Key"
description: "[auth] JWT secret and password-hash concurrency; [secrets] master key; and the sealed-storage rules for sensitive settings."
---

Both keys are generated on first start and written back to `config.toml`; most deployments never touch this page. The one rule to remember: every instance sharing the same database must use the same key values.

## [auth]

```toml
[auth]
password_hash_max_concurrency = 2
```

| Option | Default | Meaning |
| --- | --- | --- |
| `jwt_secret` | auto-generated on first start (32-byte hex) and written back to `config.toml` | HMAC key used to issue and verify JWTs. Every instance sharing the database must use the same value; rotating it invalidates every issued token |
| `password_hash_max_concurrency` | `2` | Cap on Argon2 hash/verify tasks running concurrently per process |

Each `password_hash_max_concurrency` task takes roughly 64 MiB of working memory, so the default peaks around 128 MiB; memory-constrained instances can set `1`. `0` is refused when the config is read. Raise it only after weighing instance memory and login concurrency; changes require a restart.

## [secrets]

```toml
[secrets]
master_key = "…64 hex characters…"
```

`master_key` encrypts the secrets stored in the database (SMTP password, Yggdrasil signing key, external auth client secrets) — see [the master key](#the-master-key) below.

## The master key

`[secrets] master_key` encrypts the secrets stored in the database: the SMTP password, the Yggdrasil signing key, and external auth provider client secrets. It is generated and written to `config.toml` on first start.

- Every instance using the same database must use the same key; keep it together with your backups. Losing it invalidates those secrets: re-enter the SMTP password and client secrets in the admin panel and rotate the signing key. If the master key cannot open a stored secret, startup refuses and names `secrets.master_key`.
- Length 32 to 1024 printable ASCII characters, no leading or trailing whitespace, at least 8 distinct characters; weak or malformed keys refuse to start and name `secrets.master_key`.
- `database-migrate` needs the same key (`--master-key` or `ASTER_CLI_MASTER_KEY`), and the instance serving the target database must use it too.

## Sensitive settings

`mail_smtp_password` and `yggdrasil_signature_private_key` are stored encrypted (sealed settings):

- The admin API never returns their values, only whether they are set (`sealed`: `set` / `not_set`).
- The SMTP password is write-only: entering a new value replaces it, "clear" deletes it.
- The signing key cannot be edited from the frontend.
- They must never appear in ordinary API responses, audit details, or error messages.
- Changes go through the rotate action only.

`yggdrasil_signature_public_key` is the public key published in metadata; startup and the rotate action keep it matched with the private key. The rotation flow is in [Yggdrasil Protocol](/en/reference/config/runtime/yggdrasil/#signing-keys).
