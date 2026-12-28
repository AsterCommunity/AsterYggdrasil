---
title: "External Auth Providers"
description: "Administering external sign-in providers in AsterYggdrasil: OIDC/OAuth2/GitHub/Google/Microsoft/QQ configuration, callback URLs, account creation modes, and trust boundaries."
---

Admins configure providers (OIDC, OAuth 2.0, GitHub, Google, Microsoft, QQ) under "Admin → External Login". Client secrets are encrypted with `secrets.master_key` and never shown again after saving; leaving the field untouched keeps the stored value.

Only add identity providers you trust: they take part in the login flow.

## Callback URL

Every provider returns to the same callback URL, `/api/v1/auth/external-auth/callback` under the public site URL (for example `https://ygg.example.com/api/v1/auth/external-auth/callback`). Register it as a redirect URI on the client at your identity provider; the provider list and provider page display it with a one-click copy. It depends on the public site URL: before that is set, the callback URL is not shown and provider sign-ins are refused. With multiple public site URLs configured, register the callback for each source users sign in from.

## Account creation mode

The **create account** switch defaults to off: first sign-in waits until the user confirms the email address by mail before the account is created; when on, the first sign-in creates the account immediately if the provider vouches for the address.

With mail delivery unconfigured (SMTP host and from address), the switch always behaves as on: if the provider does not vouch for the address (no email, an unverified email, or no trusted tenant/authoritative domain), no account can be created and sign-in fails with `mail.not_configured`.

## Binding and trust boundaries

- **No automatic linking:** a provider address that already belongs to an account is never linked automatically. The user signs into that account and links the provider in account settings.
- **Allowed domains** restrict which email domains may sign in through this provider.
- **Authoritative domains** are the domains this provider is authoritative for: verified addresses under them count as proven.
- **Trusted tenants** (Microsoft only): the Microsoft Entra tenant ID (UUID) this provider is configured for, trusted for authoritative domains. Enable the `xms_edov` optional claim in the app registration (Token configuration → Add optional claim → ID token), otherwise no address counts as proven because of the tenant.

## Field details

Provider fields and value ranges live in the runtime configuration part of the [configuration reference](/en/reference/configuration/).
