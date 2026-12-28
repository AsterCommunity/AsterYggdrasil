---
title: "Player Usage"
description: "AsterYggdrasil player section overview: how site accounts relate to Minecraft profiles, the two texture routes, and entry points for common player tasks."
---

This section is for you if you play Minecraft on AsterYggdrasil: signing up, creating a profile, uploading skins and capes, joining servers from your launcher — each page covers exactly one of these tasks. You do not need to read the Yggdrasil protocol first.

If you are the deployer or a server owner, walk the normal user flow once anyway. Many integration issues trace back to a missing profile, a misconfigured public URL, or a launcher still holding old tokens.

## Site accounts and Minecraft profiles

AsterYggdrasil uses site accounts as the login identity. On a fresh service there are no users, so the first account must be created through setup.

Common cases:

- No users exist yet: the first account becomes the administrator.
- An account already exists: sign in with username or email.
- Public registration is enabled: new users can register themselves.
- Registration activation or password reset is enabled: mail delivery must be configured and working.

A site account is not a Minecraft profile: the account signs you in, while the player name and UUID used on servers live on the profile. One site account can own one or more profiles, and the launcher lists them after login.

## Two texture routes

Textures have two routes, detailed in [Textures and Wardrobe](/en/players/textures/):

- **The wardrobe route**: upload textures to your own wardrobe first, then bind one of them to a profile. This fits web-based management and reusing textures across profiles owned by the same account.
- **The direct Yggdrasil route**: write a texture straight onto the target profile; launchers and compatible tools use this route.

## Common player tasks

| What you want to do | Where to go |
| --- | --- |
| Create, rename or delete a Minecraft profile | [Player Profiles](/en/players/profiles/) |
| Upload skins and capes, manage the wardrobe, use the public library | [Textures and Wardrobe](/en/players/textures/) |
| Sign in from a launcher, understand token behavior | [Launcher Login](/en/integration/launcher-login/) |
| Fill in server addresses in a launcher | [Integration Overview](/en/integration/) |
| Signed in but cannot join, skins not showing | [Troubleshooting](/en/integration/troubleshooting/) |
| Look up the answer to one specific question | [FAQ](/en/reference/faq/) |
