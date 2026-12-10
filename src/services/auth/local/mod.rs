//! Local authentication and session service.
//!
//! Split into AsterDrive-style subdomains; the facade keeps every historical
//! `local::` path stable.

pub mod shared;

mod activation;
mod email_change;
mod flow_policy;
mod password_change;
mod password_reset;
mod registration;
mod session;
mod sign_in;
mod signed_in;
mod token_scope;
mod tokens;

pub use activation::{
    ActivationOutcome, confirm_activation, remove_unactivated_accounts, request_activation,
};
pub use email_change::{
    EmailChangeConfirmed, EmailChangeRequested, cancel_email_change, confirm_email_change,
    request_email_change, resend_email_change,
};
pub use flow_policy::flow_policy;
pub use password_change::change_password;
pub use password_reset::{
    PasswordResetOutcome, PasswordResetPreview, confirm_password_reset, preview_password_reset,
    request_password_reset,
};
pub(crate) use registration::hash_new_account_password;
pub use registration::{
    RegisterOutcome, RegisterResponse, has_any_user, register, setup_first_admin,
};
pub use session::{
    AuthSessionInfo, AuthTokenBundle, AuthTokenResponse, AuthTokenStatus,
    cleanup_expired_auth_sessions, list_sessions, list_sessions_cursor, revoke_other_sessions,
    revoke_session,
};
pub use shared::{
    AuthUserInfo, auth_request_user_info, auth_user_info, hash_password_with_runtime,
    is_email_verified, validate_email, validate_password, validate_username, verify_user_password,
};
pub use sign_in::{PasswordSignIn, refresh, sign_in_with_password, sign_out};
pub(crate) use sign_in::{RequestClient, issue_panel_session};
pub use signed_in::{SignedInUser, current_user, current_user_from_token};
pub(crate) use tokens::user_agent;
