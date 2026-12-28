---
title: "Audit"
description: "The runtime audit group: audit switch, retention, and the recorded-action allowlist."
---

## Audit (audit group)

| Key | Default | Meaning |
| --- | --- | --- |
| `audit_log_enabled` | `true` | Audit recording master switch |
| `audit_log_retention_days` | `180` | Days to keep audit records; `0` keeps them forever |
| `audit_log_recorded_actions` | all actions | Allowlist of audit actions to record (JSON string array). An explicit list is taken literally: actions added by later versions are not recorded until the admin adds them |

For querying audit content and the operational guidance around background tasks, see [Audit and Tasks](/en/admin/audit-tasks/).
