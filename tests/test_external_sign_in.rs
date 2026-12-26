//! Integration tests: the external sign-in's routes (start, callback, mail step, link page) and
//! the administrators' and public provider routes.

#[macro_use]
mod common;

mod external_auth;

#[path = "external_auth/sign_in.rs"]
mod sign_in;

#[path = "external_auth/oidc_sign_in.rs"]
mod oidc_sign_in;

#[path = "external_auth/oauth2_sign_in.rs"]
mod oauth2_sign_in;

#[path = "external_auth/mail_step.rs"]
mod mail_step;

#[path = "external_auth/mail_unconfigured.rs"]
mod mail_unconfigured;

#[path = "external_auth/reverify.rs"]
mod reverify;

#[path = "external_auth/provider_admin_oidc.rs"]
mod provider_admin_oidc;

#[path = "external_auth/provider_admin_oauth2.rs"]
mod provider_admin_oauth2;

#[path = "external_auth/public_providers.rs"]
mod public_providers;

#[path = "external_auth/oidc_dex.rs"]
mod oidc_dex;
