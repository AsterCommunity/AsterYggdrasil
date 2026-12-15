//! Local authentication and session service.
//!
//! Split into AsterDrive-style subdomains behind one `local::` facade.

pub mod shared;

mod contact_verification;
mod flow_policy;
mod password_change;
mod registration;
mod session;
mod sign_in;
mod signed_in;
mod tokens;

pub use contact_verification::{
    ContactVerificationConfirmResult, PasswordResetRequestResult, RegisterActivationResendOutcome,
    cleanup_expired_contact_verification_tokens, confirm_contact_verification,
    confirm_password_reset, request_email_change, request_password_reset, resend_email_change,
    resend_register_activation,
};
pub use flow_policy::flow_policy;
pub use password_change::{change_password, change_password_with_audit};
pub use registration::{
    RegisterOutcome, RegisterResponse, has_any_user, register, setup_first_admin,
};
pub use session::{
    AuthSessionInfo, AuthTokenResponse, AuthTokenStatus, PanelSession,
    cleanup_expired_auth_sessions, list_sessions_cursor, revoke_other_sessions, revoke_session,
};
pub use shared::{
    AuthUserInfo, auth_request_user_info, auth_user_info, validate_email, validate_password,
    validate_username,
};
pub(crate) use sign_in::{
    FactorRecheck, PasswordAdmission, RequestClient, access_review_pending, admit_password,
    credential_error, issue_panel_session,
};
pub use sign_in::{
    PanelRefresh, PanelSignOut, PasswordSignIn, refresh, sign_in_with_password, sign_out,
};
pub use signed_in::{SignedInUser, current_session, current_user};
pub(crate) use tokens::user_agent;
