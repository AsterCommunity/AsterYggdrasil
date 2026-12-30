---
title: "Error Codes"
description: "AsterYggdrasil error code reference: the full site-API envelope code list, Yggdrasil protocol error bodies, and the HTTP status semantics operators meet most."
---

This page helps you read AsterYggdrasil errors: first tell which side produced the error, then which field to look at, whether you can fix it yourself, and where an admin should investigate.

If you are an ordinary player, you do not need to memorize any codes. Sending the admin the error text you saw, the time it happened, and what you were doing is usually enough.
If you write scripts, integrate APIs, or troubleshoot launchers and server joins, read on: the two endpoint families use two error formats, and mixing them up sends you down the wrong path.

## First, tell which side produced the error

| Endpoint | Error format | Who reads it |
| --- | --- | --- |
| `/api/v1` (site and admin API) | Unified envelope: top-level `code` string | Frontend, scripts, admins |
| `/api/yggdrasil` (protocol endpoints) | Yggdrasil/authlib-injector protocol error body: `error` + `errorMessage` | Launchers, authlib-injector, Minecraft servers |

The same condition surfaces differently on each side. Capability bans are the classic case: the site API returns `403` with `user_ban.forbidden`, while Yggdrasil endpoints return only a protocol error body (see [Capability bans](/en/admin/user-bans/#error-codes)). Always decide which side you are reading before interpreting the body.

## Site API: envelope and code

Success response:

```json
{ "code": "success", "msg": "", "data": { } }
```

Failure response:

```json
{
  "code": "auth.credentials_failed",
  "msg": "…",
  "error": { "retryable": false }
}
```

| Field | How to use it |
| --- | --- |
| `code` | **Stable string error code.** Frontends, scripts, and third-party clients branch on it; success is `success`. New codes are added across versions; before 1.0 a finer code may replace a coarse one, so use this table as the reference after upgrading. |
| `msg` | Human-readable explanation. Do not branch on it and do not use it as a translation key. |
| `error.retryable` | Whether retrying later is sensible. `true` does not promise success — it only means the failure looks temporary. Failures without retry semantics omit the whole `error` field. |

### How to locate an error

1. Read the HTTP status first and rule out gateway/proxy errors (those carry no envelope).
2. Use the dot prefix of `code` to find the domain: `auth.` is authentication, `minecraft_profile.` is player identities, `texture_library.` is the public texture library.
3. Match the full string in the tables below. Match complete codes; do not guess behavior from a prefix.
4. When reporting, include: `code`, `msg`, the time, and what you were doing.

## Full code list

The "What to do" column says who acts and where: player-side fixes name the player action; everything else names the admin entry point.

### Generic requests and runtime

| Code | Meaning | What to do |
| --- | --- | --- |
| `bad_request` | Request parameters or body are invalid | Check the request shape; script callers should compare against the API docs |
| `validation.field_required` | A required field is empty | Fill in the required field and retry |
| `validation.query_too_long` | The search or filter text is too long | Shorten the text and retry |
| `validation.cursor_invalid` | The pagination cursor is incomplete or invalid | Drop the cursor and page again, or send the previous page's `next_cursor` unchanged |
| `validation.request_origin_invalid` | The request origin is invalid | Retry from a page of the site; check the reverse proxy and CORS configuration |
| `request.malformed` | Request body could not be parsed (bad JSON, and similar) | Check body encoding and Content-Type |
| `request.payload_too_large` | Request body exceeds the size limit | Send a smaller body; raise the proxy body limit to match |
| `not_found` | The resource does not exist | Verify the identifier and whether it was deleted |
| `internal_server_error` | Internal server failure | Admin: check the server log for the same time window |
| `database.error` | Database connection or operation failed | Admin: check server logs and database health; usually temporary |
| `cache.error` | Cache backend operation failed | Admin: check Redis; retry once |
| `storage.error` | Object storage operation failed | Admin: check the object storage backend (see [Object storage](/en/admin/object-storage/)) |
| `config.error` | Static or runtime configuration error | Admin: verify `config.toml` or panel settings; details are in the startup/server log |
| `runtime.unavailable` | A runtime component is temporarily unavailable | Retry later; if it persists, admin: check service and cache health |
| `endpoint.not_found` | API route does not exist | Check the URL spelling and API version |
| `endpoint.method_not_allowed` | Wrong HTTP method | Check the verb (GET/PUT/DELETE) |
| `rate_limited` | Rate limit hit (HTTP 429) | Wait per `Retry-After`; frequent hits mean admin tunes the [rate-limit tiers](/en/reference/config/rate-limit/) |

### Registration and account eligibility

| Code | Meaning | What to do |
| --- | --- | --- |
| `auth.setup_required` | The instance has no initial account yet; first-run setup is needed | Open the site root and follow the setup flow to create the first account |
| `auth.setup_already_completed` | Setup is already done and cannot run again | Sign in with the existing account |
| `auth.registration_disabled` | Self-service registration is off | Ask an admin to create the account or send an invitation |
| `auth.password_policy_failed` | The password does not meet the policy | Choose a stronger password |
| `auth.current_password_required` | The sensitive operation requires confirming the current password | Enter the current password and retry |
| `auth.username_invalid` | The username format is invalid | Use 4-16 letters, numbers, underscores, or hyphens |
| `auth.email_invalid` | The email address format is invalid | Check the address and retry |
| `auth.username_exists` | The username is taken | Pick another username |
| `auth.email_exists` | The email is taken | Use another email, or recover the account via password reset |
| `auth.email_blocked` | The email is on the site's blocklist | Contact an admin, or use another email |
| `auth.email_not_allowlisted` | The email is not on the site's allowlist | An allowlist is active; ask an admin to add it or use another email |
| `auth.pending_activation` | The account has not completed email activation | Finish activation from the mailbox, or ask an admin to resend |
| `auth.contact_verification_invalid` | The email verification link or code is wrong | Start verification again; do not reuse stale links |
| `auth.contact_verification_expired` | The email verification link or code expired | Start verification again |

### Captcha

| Code | Meaning | What to do |
| --- | --- | --- |
| `auth.captcha_required` | The flow requires a captcha first | Fetch the captcha challenge, solve it, then submit |
| `auth.captcha_invalid` | The captcha answer is wrong | Refresh the captcha; each challenge allows limited attempts |
| `auth.captcha_expired` | The captcha challenge expired | Refresh the captcha and answer again |
| `auth.captcha_unavailable` | The captcha service is temporarily unavailable (HTTP 503) | Retry later; if it persists, admin: check the captcha configuration |

### Sign-in, tokens and sessions

| Code | Meaning | What to do |
| --- | --- | --- |
| `auth.credentials_failed` | Username/email or password is wrong (HTTP 401) | Re-enter carefully; if certain, ask an admin to check the account |
| `auth.token_expired` | The token expired (HTTP 401) | The frontend refreshes the session; launchers refresh or re-sign-in |
| `auth.token_invalid` | The token is invalid (HTTP 401) | Sign in again; do not reuse old tokens |
| `auth.session_not_found` | The session does not exist or was revoked | Sign in again |
| `auth.sign_in_again` | Signing in again is required to continue | Sign in again |
| `auth.user_disabled` | The account has been disabled | Contact an admin |
| `auth.password_change_required` | An admin requires a password change first | Change the password on the website before continuing |
| `auth.access_review_required` | The account needs an access review | Follow the on-screen review flow |
| `auth.access_review_not_due` | No access review is due | Continue with the normal flow |
| `auth.access_review_pending` | The post-reset access review is unfinished; only the session that signed in during the reset may continue (HTTP 409) | Finish the review on the website; launcher sessions from before cannot continue — sign in again once the review is done |
| `auth.recent_sign_in_required` | The last sign-in is too old for a sensitive operation | Sign in again, then retry the operation |
| `auth.link_not_valid` | The link is invalid, already used, or revoked | Start the flow again (invitation, verification, reset, and so on) |
| `auth.email_change_limited` | Email change requests come too often | Wait for the cooldown and retry |
| `auth.email_change_not_pending` | No email change is awaiting confirmation | Start the email change flow first |
| `auth.session_revocation_failed` | Revoking the session failed | Retry once; if it persists, admin: check the logs |
| `auth.csrf_missing` | The request lacks CSRF credentials | Refresh the page and retry; scripts must send the CSRF header |
| `auth.csrf_invalid` | The CSRF check failed | Refresh the page; do not reuse stale forms across tabs |
| `auth.passkey_login_disabled` | An admin disabled Passkey login | Use password or external login instead |
| `auth.identifier_invalid` | The username or email cannot be parsed | Check the entered username or email format |
| `auth.request_source_untrusted` | The request did not come from a trusted source (HTTP 403) | Retry from a page of the site; embedded clients should check Origin/Referer |

### Permissions

| Code | Meaning | What to do |
| --- | --- | --- |
| `forbidden` | Not allowed to do this | Check the account role; ask an admin for access |
| `auth.admin_required` | Admin permission required (out-of-scope operators get this too) | Admins grant the operator the matching scope; players use the admin channel |
| `auth.initial_admin_email_standing_blocked` | The initial admin's email proof is the instance's recovery anchor: it can be re-proven, never unproven | Do not attempt to unprove the initial admin's email |

### Passkey

| Code | Meaning | What to do |
| --- | --- | --- |
| `passkey.name_invalid` | The Passkey name is invalid | Rename and retry |
| `passkey.name_too_long` | The Passkey name is too long | Shorten it |
| `passkey.not_discoverable` | The browser or security key did not create a discoverable credential | Use a Passkey-capable device or browser and add it again |
| `passkey.not_found` | The passkey does not exist | Check whether it was deleted |
| `passkey.credential_exists` | This passkey is already registered | Use the existing passkey |
| `passkey.credential_invalid` | The browser returned an invalid passkey credential | Retry; if it persists, switch browser or device |
| `passkey.challenge_invalid` | The passkey challenge is invalid or belongs to another user | Start the passkey flow again |
| `passkey.challenge_expired` | The passkey challenge expired (HTTP 401) | Start the passkey login or registration again |

### Mail

| Code | Meaning | What to do |
| --- | --- | --- |
| `mail.not_configured` | SMTP is not configured yet (HTTP 503) | Admin: configure mail (see [Mail](/en/reference/config/runtime/mail/)) |
| `mail.delivery_failed` | SMTP delivery failed (HTTP 503, retryable) | Admin: send a test mail and check the SMTP settings and logs |
| `mail.template_invalid` | A mail template is invalid | Admin: fix the template in the panel |
| `mail.outbox_not_found` | The queried outbox record does not exist | Check the identifier; the record may have been cleaned up |
| `mail.address_invalid` | The email address is invalid | Check the recipient address and retry |
| `mail.message_invalid` | The email message is invalid | Admin: check the mail template or message content |

### External authentication

| Code | Meaning | What to do |
| --- | --- | --- |
| `external_auth.error` | The external login flow failed | Read `msg`; retry once |
| `external_auth.provider_not_found` | The provider does not exist | Check the provider identifier; admin: confirm it is configured |
| `external_auth.provider_disabled` | The provider is disabled | Use another login method, or ask an admin to enable it |
| `external_auth.provider_misconfigured` | The provider configuration is incomplete | Admin: check callback URL and client credentials (see [External login providers](/en/admin/external-auth/)) |
| `external_auth.state_invalid` | The login flow state is invalid | Start the login from the beginning |
| `external_auth.state_expired` | The login flow state expired | Start the login from the beginning |
| `external_auth.callback_failed` | The provider callback failed | Retry once; if it persists, admin: check the logs |
| `external_auth.identity_conflict` | The external identity is already linked to another account | Unlink it there first, then link this account |
| `external_auth.callback_redirect_uri_required` | The flow requires a redirect URI parameter | Send the redirect parameter per the integration docs |
| `external_auth.invalid_input` | External sign-in input is invalid | Check the request parameters and start over |
| `external_auth.issuer_url_not_configurable` | This provider uses fixed endpoints; the issuer URL is not configurable | Admin: remove the issuer URL configuration |
| `external_auth.provider_options_invalid` | The provider options do not match the provider kind | Admin: check the provider options configuration |
| `external_auth.display_name_invalid` | The provider display name is invalid | Use a non-empty name up to 128 bytes |
| `external_auth.client_id_invalid` | The client ID is invalid | Enter a non-empty client ID up to 255 bytes |
| `external_auth.return_path_invalid` | The post-login return path is too long | Shorten `return_path` to 2048 bytes or less |
| `external_auth.link_not_found` | The linked external account was not found | Refresh the account security page to check the link |

### Runtime configuration

| Code | Meaning | What to do |
| --- | --- | --- |
| `config.not_found` | The config key does not exist | Check the key name (see [Runtime config overview](/en/reference/config/runtime/)) |
| `config.read_only` | The key is read-only over the API | Sealed settings and signing keys go through their dedicated flows |
| `config.validation_failed` | The value failed validation | Change it to a valid value per the response |
| `config.value_too_large` | The value exceeds the size limit | Shorten it |
| `config.action_not_found` | The config action does not exist | Check the action name (such as `rotate_yggdrasil_signature_key`) |
| `config.action_invalid` | The action parameters are invalid | Complete the parameters per the action docs |
| `config.action_failed` | The action failed | Read the response and the server log |
| `config.value_type_invalid` | The configuration value type does not match the key | Submit the key's value type (string, boolean, list, and so on) |
| `config.signature_key_action_required` | The Yggdrasil signing key cannot be edited directly | Use the `rotate_yggdrasil_signature_key` action |
| `config.public_site_url_required` | The feature needs `public_site_url` configured first (HTTP 500) | Admin: set the public site address in the panel |
| `config.public_site_url_invalid` | The configured site address is invalid (Passkey and similar depend on a valid origin) | Admin: set `public_site_url` to a reachable http/https address |
| `frontend_config.unavailable` | The frontend bootstrap config is temporarily unavailable | Refresh the page; if it persists, admin: check the logs |

### Audit and background tasks

| Code | Meaning | What to do |
| --- | --- | --- |
| `audit_log.invalid_filter` | The audit filter is invalid | Check the filter parameters (see [Audit and background tasks](/en/admin/audit-tasks/)) |
| `task.not_found` | The task does not exist | Check the task ID; it may have been cleaned up |
| `task.invalid_state` | The task's current state does not allow the operation | Look at the current state and choose retry or cancel |
| `task.retry_not_allowed` | This task cannot be retried (still running or already succeeded) | Retry only failed or cancelled tasks |
| `task.cleanup_failed` | History cleanup failed | Admin: check the logs and retry with a narrower filter |
| `task.lease_conflict` | Task lease conflict; it is being handled elsewhere | Do not resubmit; check the latest state under `Admin -> Tasks` |
| `task.cleanup_filter_invalid` | The task cleanup filter names a status that cannot be purged | Filter only by purgeable terminal states and retry |
| `permission.not_registered` | Referenced a permission identifier that is not registered | Check the scope spelling; use only the built-in permissions shown in the panel |
| `permission.not_admin_area` | The permission is not an admin-area scope and cannot be granted to an operator | Grant only admin-area scopes shown in the panel |

### Minecraft identities

| Code | Meaning | What to do |
| --- | --- | --- |
| `minecraft_profile.not_found` | The profile does not exist | Verify the UUID; it may have been deleted |
| `minecraft_profile.uuid_invalid` | The UUID format is invalid | Use lowercase hyphenated UUIDs |
| `minecraft_profile.name_invalid` | The profile name is invalid | Pick a name that passes the naming rules |
| `minecraft_profile.name_taken` | The profile name is in use | Pick another name |
| `minecraft_profile.limit_exceeded` | The user group's profile limit is reached | Delete unused profiles, or ask an admin to adjust the [user group limits](/en/admin/#users-and-identities) |
| `minecraft_profile.delete_forbidden` | This profile may not be deleted | Read the response; contact an admin if unclear |

### Users and user groups

| Code | Meaning | What to do |
| --- | --- | --- |
| `user_ban.not_found` | The ban record does not exist | Check the record; it may be expired or revoked (see [Capability bans](/en/admin/user-bans/)) |
| `user.not_found` | The user or target account does not exist | Check whether the account was deleted |
| `user.profile_not_found` | The user profile record does not exist | Admin: check the account data |
| `user.display_name_too_long` | The display name exceeds 64 characters | Shorten the display name and save |
| `user.management_forbidden` | The current account may not manage the target account (HTTP 403) | Use the right role or an administrator account |
| `user.change_refused` | The account change was refused (HTTP 403) | Check the actor's permission and the target's role |
| `user.last_admin_protected` | The last active administrator cannot be disabled, demoted, or deleted (HTTP 403) | Keep another active administrator first |
| `user.email_standing_conflict` | Email standing cannot change in the same request as the address or activation | Split the change into two requests |
| `user_invitation.not_found` | The invitation does not exist | Check the invitation ID; it may have expired or been cleaned up |
| `user_invitation.not_pending` | The invitation is not pending | Only revoke or handle pending invitations |
| `user_invitation.issue_refused` | Issuing the invitation was refused by policy (HTTP 403) | Confirm the current account may issue invitations |
| `user_ban.already_active` | An active ban already covers the same scope | Update or revoke the original record instead of creating a new one |
| `user_ban.not_active` | The target ban is not in an active state | Only update or revoke currently active bans |
| `user_ban.duration_invalid` | The expiry is not later than the start | Fix the time range |
| `user_ban.reason_invalid` | Reason, note, or scope list is invalid | Complete the fields per the form |
| `user_ban.forbidden` | Blocked by a capability ban (HTTP 403) | Players: read the visible reason; admins: check the record in the user detail page |
| `user_group.not_found` | The user group does not exist | Check the group ID |
| `user_group.name_invalid` | The group name is invalid | Pick another name |
| `user_group.name_taken` | The group name is in use | Pick another name |
| `user_group.quota_invalid` | The quota limit is outside the storable range | Use a non-negative integer within range |
| `user_group.default_protected` | The default group is protected | Key attributes of the default group cannot change; create a new group for custom limits |
| `user_group.not_empty` | The group still has members | Move members out first, then delete |

### Textures: upload and validation

| Code | Meaning | What to do |
| --- | --- | --- |
| `minecraft_texture.not_found` | The texture record does not exist | Check the hash or ID; it may have been deleted |
| `minecraft_texture.invalid_type` | The texture type is invalid | Only skin / cape are supported |
| `minecraft_texture.upload_disabled` | An admin disabled uploads of this type | Confirm the policy with an admin |
| `minecraft_texture.invalid_png` | The file is not a valid PNG | Re-export as PNG (see [Texture pipeline](/en/reference/textures/)) |
| `minecraft_texture.invalid_dimensions` | The dimensions are out of range | Skins use multiples of `64x32`/`64x64`; capes use multiples of `64x32`/`22x17` |
| `minecraft_texture.invalid_model` | The declared texture model is invalid | Use a standard model value |
| `minecraft_texture.unsupported_mime` | The MIME type is not `image/png` | Upload as PNG |
| `minecraft_texture.too_large` | Over the size or pixel limit | Compress the image; limits in [Yggdrasil protocol config](/en/reference/config/runtime/yggdrasil/) |
| `minecraft_texture.storage_failed` | Writing the texture to object storage failed | Admin: check the object storage backend and logs |
| `minecraft_texture.bind_conflict` | Binding conflict | Refresh and retry; check the slot state |
| `minecraft_texture.limit_exceeded` | The user group's texture limit is reached | Remove unused textures, or ask an admin to adjust the group |
| `minecraft_texture.upload_expired` | The upload reservation expired | Upload the texture again |

### Textures: wardrobe

| Code | Meaning | What to do |
| --- | --- | --- |
| `wardrobe.texture_not_found` | No such texture in the wardrobe | Check the texture ID; it may have been deleted |
| `wardrobe.texture_type_mismatch` | The texture type does not match the slot | Bind skins to skin slots and capes to cape slots |
| `wardrobe.texture_delete_conflict` | Delete conflict (still referenced or state changed) | Refresh and retry |
| `wardrobe.texture_name_invalid` | The wardrobe texture name is invalid | Pick another name |
| `wardrobe.texture_name_taken` | A same-named texture already exists in the wardrobe | Pick another name |
| `wardrobe.texture_library_withdrawn` | The texture was withdrawn from the public library (HTTP 403) | It remains in the wardrobe; resubmit and pass review before binding again |
| `wardrobe.texture_duplicate` | The texture is already in the wardrobe | Use the existing entry |

### Textures: public library

| Code | Meaning | What to do |
| --- | --- | --- |
| `texture_library.tag_not_found` | The tag does not exist | Check the tag; it may have been deleted |
| `texture_library.tag_name_invalid` | The tag name is invalid | Follow the naming rules |
| `texture_library.tag_color_invalid` | The tag color is invalid | Use a valid color value |
| `texture_library.tag_name_taken` | The tag name is in use | Pick another tag name |
| `texture_library.too_many_tags` | More than 16 tags were selected | Select at most 16 tags |
| `texture_library.tag_filter_invalid` | The tag filter is invalid (for example a non-positive ID) | Send positive tag IDs only |
| `texture_library.texture_not_found` | No such texture in the public library | Check the texture ID and its publish state |
| `texture_library.round_not_found` | The library review round does not exist | Refresh the list and retry |
| `texture_library.disabled` | The public texture library is turned off | Admins can enable it (see [Library and preview](/en/reference/config/runtime/texture-library/)) |
| `texture_library.texture_not_pending` | The texture is not pending review | Review operations apply to pending submissions only |
| `texture_library.texture_not_published` | The texture is not published | Unpublish and similar apply to published textures only |
| `texture_library.review_note_invalid` | The review note is invalid | Complete or fix the note |

### Textures: reports

| Code | Meaning | What to do |
| --- | --- | --- |
| `texture_report.texture_not_reportable` | This texture cannot be reported now | Only published public textures can be reported |
| `texture_report.self_report_not_allowed` | You cannot report your own texture | Ask another user to report it |
| `texture_report.pending_exists` | A pending report already exists for this texture | Wait for an admin to handle the existing report |
| `texture_report.message_invalid` | The report message is invalid | Complete the message and submit |
| `texture_report.not_found` | The report does not exist | Check the record; it may be handled or cleaned up |
| `texture_report.not_pending` | The report is not pending | Only pending reports can be accepted or rejected |
| `texture_report.texture_id_invalid` | The texture ID in the report query is invalid | Send a positive texture ID |

### Yggdrasil session forwarding

| Code | Meaning | What to do |
| --- | --- | --- |
| `session_forward.not_found` | The forwarding server does not exist | Check the server ID; it may have been deleted |
| `session_forward.display_name_invalid` | The forwarding server display name is invalid | Use a non-empty name up to 128 bytes |
| `session_forward.base_url_invalid` | The upstream base URL is invalid | Enter a valid http/https base URL without query or fragment |
| `session_forward.base_url_taken` | The upstream base URL is already used by another forwarding server | Choose another upstream URL |
| `session_forward.base_url_immutable` | The built-in forwarding server's base URL cannot change | Built-in servers keep their fixed URL |
| `session_forward.endpoint_kind_immutable` | The built-in forwarding server's endpoint kind cannot change | Built-in servers keep their fixed kind |
| `session_forward.texture_forward_not_allowed` | The local forwarding server cannot enable texture forwarding | Keep texture forwarding off, or use a remote server |
| `session_forward.builtin_delete_forbidden` | The built-in forwarding server cannot be deleted | Only remote forwarding servers can be deleted |
| `session_forward.priority_invalid` | The priority is out of range | Enter a priority within the form range |
| `session_forward.weight_invalid` | The weight is out of range | Enter a weight within the form range |
| `session_forward.timeout_invalid` | The timeout is out of range | Enter a timeout in milliseconds within the form range |

### Avatars

| Code | Meaning | What to do |
| --- | --- | --- |
| `avatar.not_found` | No avatar exists | Check whether the user ever set one |
| `avatar.file_required` | No avatar file was sent | Pick an image and upload |
| `avatar.upload_read_failed` | Reading the uploaded avatar failed | Upload again |
| `avatar.empty_image` | The image is empty or yields no valid dimensions | Try another image |
| `avatar.source_invalid` | The avatar source is invalid | Use the in-site upload, not an external link |
| `avatar.size_invalid` | The avatar dimensions or size are invalid | Use an image that meets the requirements |
| `avatar.render_failed` | Avatar rendering failed | Upload again; if it persists, admin: check the logs |
| `avatar.output_invalid` | The avatar output is invalid | Upload again; if it persists, admin: check the logs |

## Yggdrasil protocol errors

Protocol endpoints never return the envelope. Failures return the protocol error body:

```json
{
  "error": "ForbiddenOperationException",
  "errorMessage": "Invalid token."
}
```

`error` is the stable protocol error name that launchers and authlib-injector branch on; `errorMessage` is for humans. The names in use:

| Protocol error name | HTTP | Corresponding failure | What launcher users do |
| --- | --- | --- | --- |
| `ForbiddenOperationException` | 403 | Token invalid/expired/revoked, wrong credentials, profile not owned by the account, post-reset review pending, password change required | Re-sign-in or refresh; password matters are handled on the website |
| `IllegalArgumentException` | 400 | Invalid request arguments (texture dimensions, unsupported `agent`, oversized batch lookups, and similar) | Check the request shape and texture dimension rules |
| `TooManyRequestsException` | 429 | Rate limited, response carries `Retry-After` | Wait and retry; see [Rate limiting](/en/reference/config/rate-limit/) |
| `NotFound` | 204 | No profile matched the lookup (empty body) | Verify the name or UUID exists |
| `InternalServerError` | 500 | Internal server failure | Retry later; admin: check the server log |

Boundaries for two common cases:

- Texture uploads with invalid dimensions return `IllegalArgumentException`; the full rules are in [Texture pipeline](/en/reference/textures/).
- Capability bans surface on protocol endpoints only as protocol error bodies, without the site-side ban reason; the full mapping is in [Capability bans](/en/admin/user-bans/#error-codes).

## HTTP statuses operators meet most

| Status | Common meaning | Where admins look |
| --- | --- | --- |
| `401` | Not signed in or token invalid (`auth.credentials_failed`, `auth.token_invalid`, `auth.token_expired`) | Have the user sign in again; for mass invalidation check session and key changes |
| `403` | Not permitted: `forbidden`, out-of-scope operator (`auth.admin_required`), capability ban (`user_ban.forbidden`) | Check roles, operator scopes, and ban records |
| `409` | State conflict: for example `auth.access_review_pending`, `user_ban.already_active` | Follow the matching code's row above |
| `410` | Verification link expired (`auth.contact_verification_expired`) | Have the user start verification again |
| `413` | Body too large (`request.payload_too_large`) | Check that the proxy body limit and the application configuration agree |
| `429` | Rate limited (`rate_limited` or protocol `TooManyRequestsException`) with `Retry-After` | Tune the [rate-limit tiers](/en/reference/config/rate-limit/) if frequent; behind a proxy confirm `trusted_proxies` lists every hop |
| `503` | Temporarily unavailable: `auth.captcha_unavailable`, `mail.not_configured`, `mail.delivery_failed`, `runtime.unavailable`; the readiness probe `/health/ready` also returns 503 while degraded | Handle per `code`; probe semantics in [Runtime architecture](/en/reference/runtime-architecture/) |

## What to include when reporting

Players, send the admin something like:

```text
At 2026-06-03 21:10 my skin upload failed.
Endpoint: /api/yggdrasil/api/user/profile/{uuid}/skin
Error text: IllegalArgumentException, …
```

For site API failures paste `code` and `msg`; for protocol errors paste the raw `error` and `errorMessage` without translating or trimming them.

Admins continue from here:

1. Walk the matching row's "What to do" column above.
2. Check the server log for the same window; for protocol errors follow [Troubleshooting](/en/integration/troubleshooting/).
3. For storage consistency or background tasks, check `Admin -> Tasks` (see [Audit and background tasks](/en/admin/audit-tasks/)).
4. If it is a product bug, open a [GitHub issue](https://github.com/AsterCommunity/AsterYggdrasil/issues) with the report above.

The error code is the fastest way into a problem. Paste the `code` or the protocol `error` text — not just the UI wording.
