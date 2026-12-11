//! Integration tests: the external sign-in's routes (start, callback, mail step, link page).

#[macro_use]
mod common;

mod external_auth;

#[path = "external_auth/sign_in.rs"]
mod sign_in;
