---
title: "Single-Instance systemd Deployment"
description: "AsterYggdrasil single-instance systemd deployment scenario page: runtime directory, executable, config.toml, service file, first acceptance, common environment variables, and HTTPS reverse proxy handoff."
---

:::tip[When this fits]
Long-running Linux servers — cloud hosts or bare metal — without keeping a container runtime on the host. systemd only starts the process; HTTPS, domains, and launcher discovery all belong to the reverse proxy in front — never expose port `3000` directly to the public internet.
:::

:::note[When it does not fit]

- A container environment already exists and you want faster delivery → [Docker Deployment](/en/deploy/docker/)
- Multi-instance shared state and high availability → [Multi-Instance and Load Balancing](/en/deploy/multi-instance/)
- Accounts, profiles, and textures not yet verified locally → [Getting Started](/en/start/quick-start/)

:::

## Prerequisites

- A long-running Linux host and sudo access.
- The `aster_yggdrasil` executable: build from source with `cargo build --release`; the artifact lands in `target/release/aster_yggdrasil`. The default build includes the operations subcommands; feature gating in [Operations CLI](/en/ops/cli/#feature-gating).
- For production: a resolved domain name and a reverse proxy (see [Reverse Proxy](/en/deploy/reverse-proxy/)).

The most important decision is the instance directory first, then where the config file, database, and object storage live.

## 1. Prepare the runtime directory

```bash
sudo useradd -r -s /usr/sbin/nologin asteryggdrasil
sudo mkdir -p /var/lib/asteryggdrasil/data
sudo chown -R asteryggdrasil:asteryggdrasil /var/lib/asteryggdrasil
```

## 2. Place the executable

```bash
sudo install -m 0755 ./aster_yggdrasil /usr/local/bin/aster_yggdrasil
```

## 3. Prepare the configuration file

Starting from the repository's `config.example.toml`, put the config into the instance directory:

```bash
sudo cp config.example.toml /var/lib/asteryggdrasil/data/config.toml
sudo chown asteryggdrasil:asteryggdrasil /var/lib/asteryggdrasil/data/config.toml
```

`serve` also generates a default `config.toml` with generated keys when the file is missing; prefer placing your own `config.toml` before starting in production. Relative path values (`temp_dir`, `local_root`, SQLite URLs) resolve against the config file's directory, so `local_root = "storage"` lands at `/var/lib/asteryggdrasil/data/storage`.

For long-term deployments keep the database, object storage directory, and temp directory inside the instance directory or on absolute paths, and fold them into one backup strategy — the database, `config.toml`, and object storage are backed up as a set, see [Backup and Restore](/en/ops/backup/).

## 4. Write the service file

Create `/etc/systemd/system/asteryggdrasil.service`:

```ini
[Unit]
Description=AsterYggdrasil
After=network.target

[Service]
Type=simple
User=asteryggdrasil
Group=asteryggdrasil
WorkingDirectory=/var/lib/asteryggdrasil
ExecStart=/usr/local/bin/aster_yggdrasil serve all
Restart=on-failure
RestartSec=5
Environment=ASTER__SERVER__HOST=127.0.0.1
Environment=ASTER__DATABASE__URL=sqlite:///var/lib/asteryggdrasil/data/asteryggdrasil.db?mode=rwc
# Graceful-shutdown budgets: [worker] drain defaults to 20s plus task finish 5s; TimeoutStopSec must cover the sum
TimeoutStopSec=45

[Install]
WantedBy=multi-user.target
```

Why each choice in this unit:

- `ExecStart … serve all`: one process serves HTTP traffic and consumes background tasks — the default role is right for a single instance; role splitting in [API / Worker Roles](/en/deploy/roles/).
- `ASTER__SERVER__HOST=127.0.0.1`: listen on loopback only and let the reverse proxy face the outside; `[server]` defaults to `127.0.0.1` anyway — writing it here puts the intent into the unit, see [Server and Processes](/en/reference/config/server/).
- `TimeoutStopSec=45`: the same idea as `stop_grace_period: 45s` in the Docker deployment; do not set it shorter than the sum of the two `[worker]` budgets (25 s by default) or shutdown gets cut off forcibly.
- `ASTER__DATABASE__URL`: the SQLite database lives inside the instance directory; switch to the PostgreSQL/MySQL connection string when moving backends, migration tool in [Operations CLI](/en/ops/cli/).

`Environment=` lines and `config.toml` are two spellings of the same static config: `ASTER__<SECTION>__<KEY>` overrides the matching key in `config.toml` and suits single-value overrides; larger configs stay in `config.toml`.

## 5. Start the service

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now asteryggdrasil
sudo systemctl status asteryggdrasil
```

The first start runs the schema migrations, generates `config.toml` (with generated keys), and ensures the Yggdrasil signing keys exist.

## 6. Read the logs

```bash
journalctl -u asteryggdrasil -f
```

Startup refusals (keys, database versions, out-of-range saved settings) land here; match them against [Troubleshooting](/en/ops/troubleshooting/).

## 7. Acceptance

- `systemctl status asteryggdrasil` shows `active (running)`.
- `curl http://127.0.0.1:3000/health` returns 200.
- `curl http://127.0.0.1:3000/health/ready` returns 200.
- `data/config.toml` exists where expected, with `secrets.master_key` generated.
- A real launcher signs in once and joins a test server once, with the skin loading.

The full just-started checklist is in [First-Start Checklist](/en/ops/first-check/); the full pre-launch checklist is in [Production Launch Checklist](/en/ops/launch-checklist/).

## Common environment variables

### Put the database somewhere else

```ini
Environment=ASTER__DATABASE__URL=postgres://user:password@127.0.0.1:5432/asteryggdrasil
```

### Listen on all interfaces

```ini
Environment=ASTER__SERVER__HOST=0.0.0.0
```

Only on an internal or container network; the public internet still goes through the reverse proxy, next section.

## HTTPS and domains

systemd only starts the service. TLS certificates, HTTP-to-HTTPS redirects, the launcher auto-discovery header, `trusted_proxies`, and request body limits all live at the reverse proxy layer, see [Reverse Proxy](/en/deploy/reverse-proxy/).

## Daily maintenance

- Backup: the database, `config.toml`, and object storage as a set, see [Backup and Restore](/en/ops/backup/)
- Upgrades: replace the binary, then `sudo systemctl restart asteryggdrasil`; the beta.2-and-earlier migration notes are in [Upgrade and Version Migration](/en/ops/upgrade/)
- Monitoring: probes, metrics, and what to watch, see [Monitoring](/en/ops/monitoring/)
- Troubleshooting: service won't start, readiness 503, and more, in [Troubleshooting](/en/ops/troubleshooting/)
