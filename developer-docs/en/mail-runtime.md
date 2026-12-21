# Mail Runtime Extension

The mail system is part of AsterYggdrasil account and runtime infrastructure. It provides SMTP delivery, template rendering, a durable outbox, primary-only dispatch, administrator test mail, and audit integration. Registration activation, password reset, contact-change, external-auth email verification, and login-code messages should all use this path instead of sending SMTP directly on the request path.

## Code Layout

Main modules:

| Path | Responsibility |
| --- | --- |
| `src/config/mail.rs` | Runtime mail settings, default templates, normalizers. |
| `src/config/mail_templates/` | Built-in subject and HTML templates. |
| `src/services/mail/template.rs` | Template payloads, variable lists, rendering, link construction. |
| `src/services/mail/sender.rs` | SMTP sender, test mail. |
| `aster_forge_mail` (Forge) | The `mail_outbox` table and entity, and the outbox store's claim, mark-sent, retry, and failed updates and queries; the product has no local outbox entity or repository. |
| `src/services/mail/outbox.rs` | The `MailTemplatePayload::outbox_create` enqueue helper, `OutboxMailHandler` sending, success/failure audit. |
| `src/services/mail/audit.rs` | Mail audit details and write helpers. |
| `src/runtime/tasks.rs` | Forge mail outbox component upkeep registration and the config reload subscription. |
| `src/runtime/startup/` | Runtime assembly for SMTP sender, mail outbox drain, and shutdown dependencies. |

## Runtime Config

Mail settings are declared as typed keys in `src/config/mail.rs` (`define_config_group!`) and registered into `CONFIG_REGISTRY`, under:

- `mail.config`
- `mail.template`
- `runtime.mail`

When adding a config key:

1. Add the key, value type, default, and sensitivity flag in `src/config/mail.rs`.
2. Add a reader or normalizer in the same module.
3. Update the frontend settings surface if the Admin UI needs to display it.
4. If the API contract changes, regenerate OpenAPI and frontend types.

The existing SMTP username/password contract is strict: both must be empty or both must be set. Do not bypass that check in product code.

## Templates And Payloads

Mail template codes are owned by Forge's `aster_forge_mail::MailTemplateCode`; the product maps codes to template files and config keys in `src/config/mail.rs`. Current shared codes:

```text
register_activation
contact_change_confirmation
password_reset
password_reset_notice
contact_change_notice
external_auth_email_verification
login_email_code
```

When adding a template:

1. Add the enum variant, SeaORM string value, and `as_str()` mapping in AsterForge's `MailTemplateCode`.
2. Add subject and HTML template files under `src/config/mail_templates/`.
3. Register subject/html keys and defaults in `src/config/mail.rs`.
4. Add subject/html runtime config keys in the same module (registered into the `Mail` group).
5. Add payload type, variable list, render branch, and unit tests in `src/services/mail/template.rs`.
6. Confirm `MailTemplateCode` and related DTO/schema types are registered in `src/api/openapi.rs`.
7. Regenerate frontend API types and add frontend labels if needed.

The shared `mail_outbox.template_code` schema limit is 64 bytes. Existing databases are widened by
`m20260626_000004_widen_mail_outbox_template_code`; do not edit the old foundation migration for this.

Template rendering must keep text and HTML values separate. User-controlled values must be escaped before entering HTML body output.

## Outbox And Delivery

AsterYggdrasil flows should not send SMTP directly on the request path. Inside the business transaction, use:

```text
MailTemplatePayload::outbox_create(...)
```

It goes through Forge's `MailOutboxStore::create_in`, moves external side effects into the background runtime, and avoids coupling request success to transient SMTP availability; after the transaction commits, notify the consumer with `mail_outbox_wakeup()`.

Delivery semantics (Forge's outbox store, `aster_forge_mail`):

- `list_claimable()` selects `pending`, due `retry`, and stale `processing` rows.
- `try_claim()` moves a row to `processing`.
- After SMTP succeeds, `mark_sent_with_retry()` runs. `mail_send` audit is written only after the sent state is persisted.
- Non-final failures move the row to `retry` using `retry_delay_secs()` backoff.
- Exhausted failures move the row to `failed` and write `mail_delivery_failed` audit.

The risky case is the duplicate-send window: SMTP succeeds but database `mark_sent` fails. The current implementation retries `mark_sent` briefly to reduce the chance of the next dispatch sending the same message again. Any change here needs regression coverage.

## Runtime Integration

Mail delivery runs on AsterForge's mail outbox component (`mail_outbox`), not as a background task.
Task-consuming roles mount it in `src/services/mail/outbox_runtime.rs`; `OutboxMailHandler` in
`src/services/mail/outbox.rs` sends each claimed row. Forge's outbox store hands each row to one
claiming instance at a time, so several instances can dispatch at once. Mail delivery is an external side effect; do not send
outside the outbox.

## Admin Action And OpenAPI

Administrator test mail uses a config action:

```text
POST /api/v1/admin/config/mail/action
```

Related code:

- `src/services/ops/config/actions.rs`
- `src/api/dto/admin.rs`
- `src/api/routes/admin/config.rs`
- `src/api/openapi.rs`

When adding a config action:

1. Extend `ConfigActionType`.
2. Implement the action in the service layer and decide whether it needs audit.
3. Add route OpenAPI annotations.
4. Register schemas in `src/api/openapi.rs`.
5. Regenerate OpenAPI and frontend types.
6. Update the Admin UI caller.

## Audit Contract

Mail audit actions:

- `mail_send`
- `mail_delivery_failed`

Registration points:

- `crates/aster_yggdrasil_model/src/types/audit.rs` (`AuditAction::MailSend` / `MailDeliveryFailed`)
- `src/services/ops/audit/details.rs`
- `src/services/ops/audit/presentation.rs`
- `src/services/mail/audit.rs`
- `frontend-panel/src/lib/audit.ts`

Current mail detail fields:

```text
to_address
template_code
to_name
subject
outbox_id
attempt_count
error
```

When adding fields, update backend presentation and frontend presentation fallback together. Frontend code should not parse raw detail strings.

## Tests And Generation

Useful commands:

```bash
cargo nextest run --profile ci mail_template
cargo nextest run --profile ci --test test_audit mail_outbox_dispatch_records_delivery_audit_logs
cargo nextest run --profile ci --features openapi --test generate_openapi

cd frontend-panel
bun run generate-api
bun run check
```

When changing outbox dispatch semantics, cover at least:

- Successful delivery records `mail_send`.
- Final failure records `mail_delivery_failed`.
- Retryable failure does not record final failure audit early.
- `mark_sent` failure does not record success audit.
- OpenAPI generation and frontend types still pass.
