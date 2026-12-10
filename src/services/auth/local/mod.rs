//! Local authentication and session service.
//!
//! Split into AsterDrive-style subdomains; the facade keeps every historical
//! `local::` path stable.

pub mod shared;

mod contact_verification;
mod password_change;
mod registration;
mod session;
mod sign_in;
mod signed_in;
mod token_scope;
mod tokens;

pub use contact_verification::{
    ContactVerificationConfirmResult, PasswordResetRequestResult, RegisterActivationResendOutcome,
    cleanup_expired_contact_verification_tokens, confirm_contact_verification,
    confirm_password_reset, request_email_change, request_password_reset, resend_email_change,
    resend_register_activation,
};
pub use password_change::{change_password, change_password_with_audit};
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
