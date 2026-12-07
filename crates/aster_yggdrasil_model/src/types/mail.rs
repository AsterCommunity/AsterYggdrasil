//! The product's mail templates and their outbox template codes.

use aster_forge_mail::MailTemplateCode;

const REGISTER_ACTIVATION: MailTemplateCode = MailTemplateCode::new("register_activation");
const CONTACT_CHANGE_CONFIRMATION: MailTemplateCode =
    MailTemplateCode::new("contact_change_confirmation");
const PASSWORD_RESET: MailTemplateCode = MailTemplateCode::new("password_reset");
const PASSWORD_RESET_NOTICE: MailTemplateCode = MailTemplateCode::new("password_reset_notice");
const CONTACT_CHANGE_NOTICE: MailTemplateCode = MailTemplateCode::new("contact_change_notice");
const CONTACT_CHANGE_ADDRESS_IN_USE: MailTemplateCode =
    MailTemplateCode::new("contact_change_address_in_use");
const EXTERNAL_AUTH_EMAIL_VERIFICATION: MailTemplateCode =
    MailTemplateCode::new("external_auth_email_verification");
const LOGIN_EMAIL_CODE: MailTemplateCode = MailTemplateCode::new("login_email_code");
const USER_INVITATION: MailTemplateCode = MailTemplateCode::new("user_invitation");

/// One mail the product sends. The outbox stores its [`MailTemplate::code`]; the codes are the
/// ones earlier releases stored, so queued rows keep rendering after an upgrade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MailTemplate {
    /// Account activation link after registration.
    RegisterActivation,
    /// Confirmation link for a new contact email address.
    ContactChangeConfirmation,
    /// Password reset link.
    PasswordReset,
    /// Notice that the password was reset.
    PasswordResetNotice,
    /// Notice to the old address that the contact email changed.
    ContactChangeNotice,
    /// Notice to an address another account already owns that someone asked
    /// to change their account email to it; sent instead of a confirmation link.
    ContactChangeAddressInUse,
    /// Email verification during an external sign-in.
    ExternalAuthEmailVerification,
    /// One-time sign-in code.
    LoginEmailCode,
    /// Invitation to register.
    UserInvitation,
}

impl MailTemplate {
    /// Every template, in declaration order.
    pub const ALL: [Self; 9] = [
        Self::RegisterActivation,
        Self::ContactChangeConfirmation,
        Self::PasswordReset,
        Self::PasswordResetNotice,
        Self::ContactChangeNotice,
        Self::ContactChangeAddressInUse,
        Self::ExternalAuthEmailVerification,
        Self::LoginEmailCode,
        Self::UserInvitation,
    ];

    /// The template code stored on the outbox row.
    pub const fn code(self) -> MailTemplateCode {
        match self {
            Self::RegisterActivation => REGISTER_ACTIVATION,
            Self::ContactChangeConfirmation => CONTACT_CHANGE_CONFIRMATION,
            Self::PasswordReset => PASSWORD_RESET,
            Self::PasswordResetNotice => PASSWORD_RESET_NOTICE,
            Self::ContactChangeNotice => CONTACT_CHANGE_NOTICE,
            Self::ContactChangeAddressInUse => CONTACT_CHANGE_ADDRESS_IN_USE,
            Self::ExternalAuthEmailVerification => EXTERNAL_AUTH_EMAIL_VERIFICATION,
            Self::LoginEmailCode => LOGIN_EMAIL_CODE,
            Self::UserInvitation => USER_INVITATION,
        }
    }

    /// The stable wire name, equal to the stored code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RegisterActivation => "register_activation",
            Self::ContactChangeConfirmation => "contact_change_confirmation",
            Self::PasswordReset => "password_reset",
            Self::PasswordResetNotice => "password_reset_notice",
            Self::ContactChangeNotice => "contact_change_notice",
            Self::ContactChangeAddressInUse => "contact_change_address_in_use",
            Self::ExternalAuthEmailVerification => "external_auth_email_verification",
            Self::LoginEmailCode => "login_email_code",
            Self::UserInvitation => "user_invitation",
        }
    }

    /// The template a stored code names, or `None` for a code this product never sends.
    pub fn from_code(code: &MailTemplateCode) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|template| template.as_str() == code.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::MailTemplate;

    #[test]
    fn codes_round_trip_and_match_wire_names() {
        for template in MailTemplate::ALL {
            assert_eq!(template.code().as_str(), template.as_str());
            assert_eq!(MailTemplate::from_code(&template.code()), Some(template));
        }
        assert_eq!(
            MailTemplate::from_code(&aster_forge_mail::MailTemplateCode::new("other")),
            None
        );
    }
}
