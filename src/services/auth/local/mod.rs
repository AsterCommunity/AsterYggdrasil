//! Local authentication and session service.
//!
//! Split into AsterDrive-style subdomains behind one `local::` facade.

pub mod shared;

mod access_review;
mod activation;
mod email_change;
mod flow_policy;
mod password_change;
mod password_reset;
mod registration;
mod reverify;
mod session;
mod sign_in;
mod signed_in;
mod tokens;

pub use access_review::finish_access_review;
pub use activation::{ActivationOutcome, confirm_activation, request_activation};
pub use email_change::{
    EmailChangeCancelled, EmailChangeConfirmed, EmailChangeRequested, cancel_email_change,
    confirm_email_change, request_email_change, resend_email_change,
};
pub use flow_policy::flow_policy;
pub use password_change::change_password;
pub use password_reset::{
    PasswordResetOutcome, PasswordResetPreview, PasswordResetResponse, confirm_password_reset,
    preview_password_reset, request_password_reset,
};
pub use registration::{
    RegisterOutcome, RegisterResponse, has_any_user, register, setup_first_admin,
};
pub use reverify::{PasswordReverification, reverify_with_password};
pub(crate) use reverify::{ReverifyMethod, confirm_in_place};
pub use session::{
    AuthSessionInfo, AuthTokenResponse, AuthTokenStatus, PanelSession, list_sessions_cursor,
    revoke_other_sessions, revoke_session,
};
pub use shared::{
    AuthUserInfo, CurrentUserInfo, auth_request_user_info, auth_user_info, current_user_info,
    new_password_error, password_rejected, validate_email, validate_username,
};
pub(crate) use sign_in::{
    FactorRecheck, PasswordAdmission, RequestClient, admit_password, credential_error,
    issue_panel_session,
};
pub use sign_in::{
    PanelRefresh, PanelSignOut, PasswordSignIn, refresh, sign_in_with_password, sign_out,
};
pub use signed_in::{SignedInUser, current_session, current_user};
pub(crate) use tokens::user_agent;
