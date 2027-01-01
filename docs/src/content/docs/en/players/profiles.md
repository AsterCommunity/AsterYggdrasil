---
title: "Player Identities"
description: "The player view of Minecraft identities: creating, renaming and deleting them, and how they divide work with the wardrobe."
---

:::tip[What this page covers]
The Minecraft profiles under your account: creating, renaming, and deleting them, plus how profiles divide work with the wardrobe. A profile is your identity on the server: the player name, UUID, and texture properties all belong to it, while signing in stays with your site account. The two are not interchangeable.
:::

AsterYggdrasil models profiles separately instead of mixing them into the user table, so one site account can own multiple Minecraft profiles and administrators can inspect the account-to-profile relationship clearly.

## Create and List

Manage the profiles under your own account from the account center: sign in, open the `Player identities` page, click `Create identity`, and enter a name; once it passes validation the profile exists, and its UUID stays fixed from that moment. The list is searchable across all profiles under your account.

Select a profile in the list and the workbench on the right offers `Rename`, `Delete`, and the skin and cape slots.

The admin side (server-wide listing, per-user lookup, renaming, texture and profile deletion) lives in the matching Admin Console pages, see [Admin Console](/en/admin/).

## Relation to Wardrobe

To upload and reuse textures from the web, go to the `Wardrobe` page in the account center first: click `Upload texture`, pick a skin or cape file, and it lands in your wardrobe; from there, bind it to a profile's skin or cape slot.

This does not conflict with direct Yggdrasil upload: direct upload writes the processed texture onto the target profile, which is the route launchers take; the wardrobe is your personal texture library, better suited to reuse and management. For upload requirements, the public library, and the full picture of both routes, see [Textures and Wardrobe](/en/players/textures/).

## Name Rules

By default, player names contain 3–16 ASCII letters, digits or underscores. A site administrator can [change the rule](/en/reference/config/runtime/yggdrasil/#player-name-rule) to allow other characters, including Chinese. When creating or renaming a profile, the server removes control and formatting characters and normalizes the name to Unicode NFC before checking for duplicates.

Renaming happens on the same `Player identities` page: select a profile, click `Rename`, and enter the new name. The server keeps the original profile UUID, texture bindings, and audit trail; Yggdrasil tokens bound to that profile are marked temporarily invalid, and the launcher refreshes to receive a new token with the new name.

:::caution[Never edit the database directly]
Launcher caches, tokens, audit logs, server allowlists, and texture properties all carry the name. Editing the database directly bypasses the site and leaves all of them stale.
:::

There is no name history table in the current model.

## Deletion Semantics

Deleting a profile is more than removing one row; all of the following happen:

- Deletes the profile row.
- Deletes texture rows linked to the profile.
- Deletes unreferenced texture objects by reference count.
- Revokes Yggdrasil tokens whose selectedProfile points to the profile.
- Writes an audit log entry.

If multiple profiles reference the same texture hash, deleting one profile does not remove an object that is still referenced by another profile.

## Disable and Ban

Want to take a profile out of use temporarily? The current version has no switch for that: there is no `profile.disabled` field. Disabling a profile touches login, join, hasJoined, texture reads, admin display, and audit policy, so it should be defined together with a future unified ban system.

Until that system lands, deletion is the only way to retire a profile: follow the full flow under Deletion Semantics above. Do not add temporary disable fields or bypass it.
