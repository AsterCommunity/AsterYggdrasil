//! Mail runtime settings: the SMTP settings and the editable templates.

use aster_forge_config::system::{ConfigKey, ConfigReadError, SyncConfigSnapshot};
use aster_forge_mail::{
    MailRuntimeSettings, MailTemplateBody, MailTemplateCode, MailTemplateSubject,
};

use crate::config::definitions::{
    MAIL_FROM_ADDRESS, MAIL_FROM_NAME, MAIL_SECURITY, MAIL_SMTP_HOST, MAIL_SMTP_PASSWORD,
    MAIL_SMTP_PORT, MAIL_SMTP_USERNAME, MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_HTML,
    MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_SUBJECT, MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_HTML,
    MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_SUBJECT, MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_HTML,
    MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_SUBJECT,
    MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_HTML,
    MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_SUBJECT, MAIL_TEMPLATE_LOGIN_EMAIL_CODE_HTML,
    MAIL_TEMPLATE_LOGIN_EMAIL_CODE_SUBJECT, MAIL_TEMPLATE_PASSWORD_RESET_HTML,
    MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_HTML, MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_SUBJECT,
    MAIL_TEMPLATE_PASSWORD_RESET_SUBJECT, MAIL_TEMPLATE_REGISTER_ACTIVATION_HTML,
    MAIL_TEMPLATE_REGISTER_ACTIVATION_SUBJECT, MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_HTML,
    MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_SUBJECT, MAIL_TEMPLATE_USER_INVITATION_HTML,
    MAIL_TEMPLATE_USER_INVITATION_SUBJECT, Product, built_in,
};

/// The sender name stored when nothing else is configured.
pub const DEFAULT_MAIL_FROM_NAME: &str = "AsterYggdrasil";

/// One of the mails AsterYggdrasil sends: its outbox code, its editable subject and body
/// settings, and their bundled defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MailTemplate {
    /// The account activation link after registration.
    RegisterActivation,
    /// The confirmation link for a new email address.
    ContactChangeConfirmation,
    /// The password reset link.
    PasswordReset,
    /// The notice that the password was reset.
    PasswordResetNotice,
    /// The notice to the old address that the email address changed.
    ContactChangeNotice,
    /// The confirmation link for an external sign-in's email address.
    ExternalAuthEmailVerification,
    /// The email sign-in code.
    LoginEmailCode,
    /// The invitation to create an account.
    UserInvitation,
    /// The notice to the owner of an address someone tried to change their account's address
    /// to; it names neither account.
    EmailAddressInUse,
    /// The notice that an external provider's account was linked to the account: a new way to
    /// sign in.
    SignInMethodAdded,
}

impl MailTemplate {
    /// Every template, in this order.
    pub const ALL: [Self; 10] = [
        Self::RegisterActivation,
        Self::ContactChangeConfirmation,
        Self::PasswordReset,
        Self::PasswordResetNotice,
        Self::ContactChangeNotice,
        Self::ExternalAuthEmailVerification,
        Self::LoginEmailCode,
        Self::UserInvitation,
        Self::EmailAddressInUse,
        Self::SignInMethodAdded,
    ];

    /// The code an outbox row stores for this template.
    #[must_use]
    pub const fn code(self) -> MailTemplateCode {
        MailTemplateCode::new(match self {
            Self::RegisterActivation => "register_activation",
            Self::ContactChangeConfirmation => "contact_change_confirmation",
            Self::PasswordReset => "password_reset",
            Self::PasswordResetNotice => "password_reset_notice",
            Self::ContactChangeNotice => "contact_change_notice",
            Self::ExternalAuthEmailVerification => "external_auth_email_verification",
            Self::LoginEmailCode => "login_email_code",
            Self::UserInvitation => "user_invitation",
            Self::EmailAddressInUse => "email_address_in_use",
            Self::SignInMethodAdded => "sign_in_method_added",
        })
    }

    /// The template an outbox row's code names, if it is one of AsterYggdrasil's.
    #[must_use]
    pub fn from_code(code: &MailTemplateCode) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|template| template.code() == *code)
    }

    /// The setting holding the subject.
    #[must_use]
    pub const fn subject_key(self) -> &'static ConfigKey<MailTemplateSubject, Product> {
        match self {
            Self::RegisterActivation => &MAIL_TEMPLATE_REGISTER_ACTIVATION_SUBJECT,
            Self::ContactChangeConfirmation => &MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_SUBJECT,
            Self::PasswordReset => &MAIL_TEMPLATE_PASSWORD_RESET_SUBJECT,
            Self::PasswordResetNotice => &MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_SUBJECT,
            Self::ContactChangeNotice => &MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_SUBJECT,
            Self::ExternalAuthEmailVerification => {
                &MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_SUBJECT
            }
            Self::LoginEmailCode => &MAIL_TEMPLATE_LOGIN_EMAIL_CODE_SUBJECT,
            Self::UserInvitation => &MAIL_TEMPLATE_USER_INVITATION_SUBJECT,
            Self::EmailAddressInUse => &MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_SUBJECT,
            Self::SignInMethodAdded => &MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_SUBJECT,
        }
    }

    /// The setting holding the HTML body.
    #[must_use]
    pub const fn body_key(self) -> &'static ConfigKey<MailTemplateBody, Product> {
        match self {
            Self::RegisterActivation => &MAIL_TEMPLATE_REGISTER_ACTIVATION_HTML,
            Self::ContactChangeConfirmation => &MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_HTML,
            Self::PasswordReset => &MAIL_TEMPLATE_PASSWORD_RESET_HTML,
            Self::PasswordResetNotice => &MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_HTML,
            Self::ContactChangeNotice => &MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_HTML,
            Self::ExternalAuthEmailVerification => {
                &MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_HTML
            }
            Self::LoginEmailCode => &MAIL_TEMPLATE_LOGIN_EMAIL_CODE_HTML,
            Self::UserInvitation => &MAIL_TEMPLATE_USER_INVITATION_HTML,
            Self::EmailAddressInUse => &MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_HTML,
            Self::SignInMethodAdded => &MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_HTML,
        }
    }

    /// The bundled subject, from `mail_templates/`.
    #[must_use]
    pub fn default_subject(self) -> MailTemplateSubject {
        built_in(self.bundled_subject())
    }

    /// The bundled HTML body, from `mail_templates/`.
    #[must_use]
    pub fn default_body(self) -> MailTemplateBody {
        built_in(self.bundled_body())
    }

    const fn index(self) -> usize {
        match self {
            Self::RegisterActivation => 0,
            Self::ContactChangeConfirmation => 1,
            Self::PasswordReset => 2,
            Self::PasswordResetNotice => 3,
            Self::ContactChangeNotice => 4,
            Self::ExternalAuthEmailVerification => 5,
            Self::LoginEmailCode => 6,
            Self::UserInvitation => 7,
            Self::EmailAddressInUse => 8,
            Self::SignInMethodAdded => 9,
        }
    }

    fn bundled_subject(self) -> &'static str {
        match self {
            Self::RegisterActivation => {
                include_str!("mail_templates/register_activation.subject.txt")
            }
            Self::ContactChangeConfirmation => {
                include_str!("mail_templates/contact_change_confirmation.subject.txt")
            }
            Self::PasswordReset => include_str!("mail_templates/password_reset.subject.txt"),
            Self::PasswordResetNotice => {
                include_str!("mail_templates/password_reset_notice.subject.txt")
            }
            Self::ContactChangeNotice => {
                include_str!("mail_templates/contact_change_notice.subject.txt")
            }
            Self::ExternalAuthEmailVerification => {
                include_str!("mail_templates/external_auth_email_verification.subject.txt")
            }
            Self::LoginEmailCode => include_str!("mail_templates/login_email_code.subject.txt"),
            Self::UserInvitation => include_str!("mail_templates/user_invitation.subject.txt"),
            Self::EmailAddressInUse => {
                include_str!("mail_templates/email_address_in_use.subject.txt")
            }
            Self::SignInMethodAdded => {
                include_str!("mail_templates/sign_in_method_added.subject.txt")
            }
        }
        .trim_end_matches(['\r', '\n'])
    }

    fn bundled_body(self) -> &'static str {
        match self {
            Self::RegisterActivation => include_str!("mail_templates/register_activation.html"),
            Self::ContactChangeConfirmation => {
                include_str!("mail_templates/contact_change_confirmation.html")
            }
            Self::PasswordReset => include_str!("mail_templates/password_reset.html"),
            Self::PasswordResetNotice => include_str!("mail_templates/password_reset_notice.html"),
            Self::ContactChangeNotice => include_str!("mail_templates/contact_change_notice.html"),
            Self::ExternalAuthEmailVerification => {
                include_str!("mail_templates/external_auth_email_verification.html")
            }
            Self::LoginEmailCode => include_str!("mail_templates/login_email_code.html"),
            Self::UserInvitation => include_str!("mail_templates/user_invitation.html"),
            Self::EmailAddressInUse => include_str!("mail_templates/email_address_in_use.html"),
            Self::SignInMethodAdded => include_str!("mail_templates/sign_in_method_added.html"),
        }
        .trim_end_matches(['\r', '\n'])
    }
}

/// The SMTP settings the stored values give.
///
/// # Errors
/// Returns the [`ConfigReadError`] of a stored value that does not parse.
pub fn build_mail_settings(
    values: &SyncConfigSnapshot<Product>,
) -> Result<MailRuntimeSettings, ConfigReadError> {
    Ok(MailRuntimeSettings {
        smtp_host: MAIL_SMTP_HOST.read(values)?.into_string(),
        smtp_port: MAIL_SMTP_PORT.read(values)?,
        smtp_username: MAIL_SMTP_USERNAME.read(values)?,
        smtp_password: MAIL_SMTP_PASSWORD.read(values)?,
        from_address: MAIL_FROM_ADDRESS.read(values)?.into_string(),
        from_name: MAIL_FROM_NAME.read(values)?.into_string(),
        encryption_enabled: MAIL_SECURITY.read(values)?.get(),
    })
}

/// Every template's subject and body as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTemplates {
    /// `(subject, body)` by [`MailTemplate::index`].
    entries: Vec<(MailTemplateSubject, MailTemplateBody)>,
}

impl MailTemplates {
    /// The templates the stored values give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        let entries = MailTemplate::ALL
            .into_iter()
            .map(|template| {
                Ok((
                    template.subject_key().read(values)?,
                    template.body_key().read(values)?,
                ))
            })
            .collect::<Result<_, ConfigReadError>>()?;
        Ok(Self { entries })
    }

    /// The subject of `template`.
    #[must_use]
    pub fn subject(&self, template: MailTemplate) -> &str {
        self.entries
            .get(template.index())
            .map_or("", |(subject, _)| subject.as_str())
    }

    /// The HTML body of `template`.
    #[must_use]
    pub fn body(&self, template: MailTemplate) -> &str {
        self.entries
            .get(template.index())
            .map_or("", |(_, body)| body.as_str())
    }
}

#[cfg(test)]
mod tests;
