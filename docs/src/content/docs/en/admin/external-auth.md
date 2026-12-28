---
title: "External Auth Providers"
description: "Administering external sign-in in AsterYggdrasil: OIDC/OAuth2/GitHub/Google/Microsoft/QQ setup order, callback URLs, account creation modes, binding policy, trust boundaries, and pre-launch checks."
---

:::tip[What this page covers]
The admin view of external sign-in: how to wire up identity providers, how to register the callback URL, when a first sign-in creates an account, and which addresses fail the trust boundaries.
Users link external identities themselves in account settings; provider field definitions and value ranges live in the runtime configuration part of the [configuration reference](/en/reference/config/).
:::

Providers support OIDC, OAuth 2.0, GitHub, Google, Microsoft and QQ. Client secrets are encrypted with `secrets.master_key` and never shown again after saving; leaving the field untouched keeps the stored value.

## Setup order

1. Set the public site URL to the real external address under `Admin Console -> System Settings -> Site -> Public URLs`
2. Create the application at your identity provider and prepare the Client ID (plus the Client Secret for a confidential client)
3. Create the provider under `Admin Console -> External Auth` and save
4. Copy the callback URL shown after saving
5. Register that callback URL as the client's redirect URI at the identity provider
6. Decide the account creation mode (next section)
7. Walk the full path once with a real account: sign-in, first-login account creation, and linking

:::caution[The callback URL depends on the public site URL]
Every provider returns to the same callback URL: `/api/v1/auth/external-auth/callback` under the public site URL (for example `https://ygg.example.com/api/v1/auth/external-auth/callback`). The provider list and provider page display it with a one-click copy.

Until the public site URL is set, the provider page does not show the callback URL and provider sign-ins are refused; with multiple public site URLs configured, register the callback for each source users sign in from. When the public site URL changes, the callback URL changes with it and the address registered at the provider must be updated.
:::

## Account creation mode

The provider's **create account** switch decides whether a first sign-in creates the account automatically:

- Off (default): the first sign-in waits until the user confirms the email address by mail before the account is created
- On: the first sign-in creates the account immediately if the provider vouches for the address

With mail delivery unconfigured (SMTP host and from address), the switch always behaves as on: if the provider does not vouch for the address (no email, an unverified email, or no trusted tenant/authoritative domain), no account can be created and sign-in fails with `mail.not_configured`.

## Binding and trust boundaries

- **No automatic linking:** a provider address that already belongs to an account is never linked automatically. The user signs into that account and links the provider in account settings.
- **Allowed domains** restrict which email domains may sign in through this provider.
- **Authoritative domains** are the domains this provider is authoritative for: verified addresses under them count as proven.
- **Trusted tenants** (Microsoft only): the Microsoft Entra tenant ID (UUID) this provider is configured for, trusted for authoritative domains. Enable the `xms_edov` optional claim in the app registration (Token configuration → Add optional claim → ID token), otherwise no address counts as proven because of the tenant.

## Pre-launch checks

- Walk the full path once with a real account: sign-in, first-login account creation, and linking an existing account from account settings
- If the site has no mail configured, confirm that external sign-in fails with `mail.not_configured` as expected when the address is not vouched for, instead of stalling halfway
- On deployments with multiple public site URLs, run the flow once per source

## What depends on mail configuration

External sign-in itself does not require mail, but these neighbouring abilities do not work without it:

- Inviting users (invitation links are sent only by mail)
- The first-login email confirmation when the create-account switch is off
- Activation and password-reset mail in the account flows

:::caution[Get mail working before letting external sign-in create accounts]
In the wrong order, the user completes the provider sign-in but the account never materializes because it is waiting on email confirmation. Set delivery up first under `Admin Console -> System Settings -> Mail`.
:::
