//! Mail runtime settings: the SMTP settings and the editable templates.

use aster_forge_config::system::{
    ConfigKey, ConfigReadError, ConfigValueLookup, SealedSecret, SyncConfigSnapshot,
};
use aster_forge_mail::{
    DEFAULT_MAIL_SECURITY, DEFAULT_MAIL_SMTP_PORT, MailFromAddress, MailFromName,
    MailRuntimeSettings, MailSecurity, MailTemplateBody, MailTemplateCode, MailTemplateSubject,
    SmtpHost, SmtpPort,
};
use aster_forge_utils::setting::Switch;
use aster_yggdrasil_migration::secrets::{
    OpenSecretError, SealedSecretSubject, SealedSetting, SecretKeys,
};

use crate::config::definitions::{
    CONFIG_CATEGORY_MAIL_CONFIG, CONFIG_CATEGORY_MAIL_TEMPLATE, Product,
};

aster_forge_config::define_config_group! {
    /// The SMTP and mail template settings.
    pub group Mail: ConfigGroup<Product>;
    /// SMTP server hostname used for transactional email delivery.
    pub const MAIL_SMTP_HOST: SmtpHost = ("mail_smtp_host", SmtpHost::default)
        .i18n("settings_item_mail_smtp_host_label", "settings_item_mail_smtp_host_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP server hostname used for transactional email delivery")
        .validated_with(crate::config::mail_only::check_smtp_host);
    /// SMTP server port used for transactional email delivery.
    pub const MAIL_SMTP_PORT: SmtpPort = ("mail_smtp_port", || DEFAULT_MAIL_SMTP_PORT)
        .i18n("settings_item_mail_smtp_port_label", "settings_item_mail_smtp_port_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP server port used for transactional email delivery");
    /// SMTP username for authenticated mail delivery.
    pub const MAIL_SMTP_USERNAME: String = ("mail_smtp_username", String::new)
        .i18n("settings_item_mail_smtp_username_label", "settings_item_mail_smtp_username_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP username for authenticated mail delivery");
    /// SMTP password for authenticated mail delivery, stored sealed with `secrets.master_key`
    /// (`SealedSetting::SmtpPassword`) and opened only where the SMTP transport is built.
    pub const MAIL_SMTP_PASSWORD: SealedSecret = ("mail_smtp_password", SealedSecret::default)
        .i18n("settings_item_mail_smtp_password_label", "settings_item_mail_smtp_password_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP password for authenticated mail delivery (write-only, stored encrypted)");
    /// From address used for transactional email delivery.
    pub const MAIL_FROM_ADDRESS: MailFromAddress = ("mail_from_address", MailFromAddress::default)
        .i18n("settings_item_mail_from_address_label", "settings_item_mail_from_address_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("From address used for transactional email delivery")
        .validated_with(crate::config::mail_only::check_from_address);
    /// Display name used for transactional email delivery.
    pub const MAIL_FROM_NAME: MailFromName = ("mail_from_name", || DEFAULT_MAIL_FROM_NAME)
        .i18n("settings_item_mail_from_name_label", "settings_item_mail_from_name_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("Display name used for transactional email delivery");
    /// Whether SMTP uses encryption. Port 465 uses implicit TLS; other ports use STARTTLS when enabled.
    pub const MAIL_SECURITY: Switch = ("mail_security", || Switch::from(DEFAULT_MAIL_SECURITY.encrypts()))
        .i18n("settings_item_mail_security_label", "settings_item_mail_security_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("Whether SMTP uses encryption. Port 465 uses implicit TLS; other ports use STARTTLS when enabled");
    /// Subject template for registration activation emails.
    pub const MAIL_TEMPLATE_REGISTER_ACTIVATION_SUBJECT: MailTemplateSubject = ("mail_template_register_activation_subject", || MailTemplate::RegisterActivation.default_subject())
        .i18n("settings_item_mail_template_register_activation_subject_label", "settings_item_mail_template_register_activation_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for registration activation emails");
    /// HTML template for registration activation emails.
    pub const MAIL_TEMPLATE_REGISTER_ACTIVATION_HTML: MailTemplateBody = ("mail_template_register_activation_html", || MailTemplate::RegisterActivation.default_body())
        .i18n("settings_item_mail_template_register_activation_html_label", "settings_item_mail_template_register_activation_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for registration activation emails");
    /// Subject template for contact change confirmation emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_SUBJECT: MailTemplateSubject = ("mail_template_contact_change_confirmation_subject", || MailTemplate::ContactChangeConfirmation.default_subject())
        .i18n("settings_item_mail_template_contact_change_confirmation_subject_label", "settings_item_mail_template_contact_change_confirmation_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for contact change confirmation emails");
    /// HTML template for contact change confirmation emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_HTML: MailTemplateBody = ("mail_template_contact_change_confirmation_html", || MailTemplate::ContactChangeConfirmation.default_body())
        .i18n("settings_item_mail_template_contact_change_confirmation_html_label", "settings_item_mail_template_contact_change_confirmation_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for contact change confirmation emails");
    /// Subject template for password reset emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_SUBJECT: MailTemplateSubject = ("mail_template_password_reset_subject", || MailTemplate::PasswordReset.default_subject())
        .i18n("settings_item_mail_template_password_reset_subject_label", "settings_item_mail_template_password_reset_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for password reset emails");
    /// HTML template for password reset emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_HTML: MailTemplateBody = ("mail_template_password_reset_html", || MailTemplate::PasswordReset.default_body())
        .i18n("settings_item_mail_template_password_reset_html_label", "settings_item_mail_template_password_reset_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for password reset emails");
    /// Subject template for password reset notice emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_SUBJECT: MailTemplateSubject = ("mail_template_password_reset_notice_subject", || MailTemplate::PasswordResetNotice.default_subject())
        .i18n("settings_item_mail_template_password_reset_notice_subject_label", "settings_item_mail_template_password_reset_notice_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for password reset notice emails");
    /// HTML template for password reset notice emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_HTML: MailTemplateBody = ("mail_template_password_reset_notice_html", || MailTemplate::PasswordResetNotice.default_body())
        .i18n("settings_item_mail_template_password_reset_notice_html_label", "settings_item_mail_template_password_reset_notice_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for password reset notice emails");
    /// Subject template for contact change notice emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_SUBJECT: MailTemplateSubject = ("mail_template_contact_change_notice_subject", || MailTemplate::ContactChangeNotice.default_subject())
        .i18n("settings_item_mail_template_contact_change_notice_subject_label", "settings_item_mail_template_contact_change_notice_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for contact change notice emails");
    /// HTML template for contact change notice emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_HTML: MailTemplateBody = ("mail_template_contact_change_notice_html", || MailTemplate::ContactChangeNotice.default_body())
        .i18n("settings_item_mail_template_contact_change_notice_html_label", "settings_item_mail_template_contact_change_notice_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for contact change notice emails");
    /// Subject template for external auth email verification emails.
    pub const MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_SUBJECT: MailTemplateSubject = ("mail_template_external_auth_email_verification_subject", || MailTemplate::ExternalAuthEmailVerification.default_subject())
        .i18n("settings_item_mail_template_external_auth_email_verification_subject_label", "settings_item_mail_template_external_auth_email_verification_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for external auth email verification emails");
    /// HTML template for external auth email verification emails.
    pub const MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_HTML: MailTemplateBody = ("mail_template_external_auth_email_verification_html", || MailTemplate::ExternalAuthEmailVerification.default_body())
        .i18n("settings_item_mail_template_external_auth_email_verification_html_label", "settings_item_mail_template_external_auth_email_verification_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for external auth email verification emails");
    /// Subject template for login email code messages.
    pub const MAIL_TEMPLATE_LOGIN_EMAIL_CODE_SUBJECT: MailTemplateSubject = ("mail_template_login_email_code_subject", || MailTemplate::LoginEmailCode.default_subject())
        .i18n("settings_item_mail_template_login_email_code_subject_label", "settings_item_mail_template_login_email_code_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for login email code messages");
    /// HTML template for login email code messages.
    pub const MAIL_TEMPLATE_LOGIN_EMAIL_CODE_HTML: MailTemplateBody = ("mail_template_login_email_code_html", || MailTemplate::LoginEmailCode.default_body())
        .i18n("settings_item_mail_template_login_email_code_html_label", "settings_item_mail_template_login_email_code_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for login email code messages");
    /// Subject template for user invitation emails.
    pub const MAIL_TEMPLATE_USER_INVITATION_SUBJECT: MailTemplateSubject = ("mail_template_user_invitation_subject", || MailTemplate::UserInvitation.default_subject())
        .i18n("settings_item_mail_template_user_invitation_subject_label", "settings_item_mail_template_user_invitation_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for user invitation emails");
    /// HTML template for user invitation emails.
    pub const MAIL_TEMPLATE_USER_INVITATION_HTML: MailTemplateBody = ("mail_template_user_invitation_html", || MailTemplate::UserInvitation.default_body())
        .i18n("settings_item_mail_template_user_invitation_html_label", "settings_item_mail_template_user_invitation_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for user invitation emails");
    /// Subject template for the notice that an address is already in use.
    pub const MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_SUBJECT: MailTemplateSubject = ("mail_template_email_address_in_use_subject", || MailTemplate::EmailAddressInUse.default_subject())
        .i18n("settings_item_mail_template_email_address_in_use_subject_label", "settings_item_mail_template_email_address_in_use_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for the notice that an address is already in use");
    /// HTML template for the notice that an address is already in use.
    pub const MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_HTML: MailTemplateBody = ("mail_template_email_address_in_use_html", || MailTemplate::EmailAddressInUse.default_body())
        .i18n("settings_item_mail_template_email_address_in_use_html_label", "settings_item_mail_template_email_address_in_use_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for the notice that an address is already in use");
    /// Subject template for the notice of a new way to sign in.
    pub const MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_SUBJECT: MailTemplateSubject = ("mail_template_sign_in_method_added_subject", || MailTemplate::SignInMethodAdded.default_subject())
        .i18n("settings_item_mail_template_sign_in_method_added_subject_label", "settings_item_mail_template_sign_in_method_added_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for the notice of a new way to sign in");
    /// HTML template for the notice of a new way to sign in.
    pub const MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_HTML: MailTemplateBody = ("mail_template_sign_in_method_added_html", || MailTemplate::SignInMethodAdded.default_body())
        .i18n("settings_item_mail_template_sign_in_method_added_html_label", "settings_item_mail_template_sign_in_method_added_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for the notice of a new way to sign in");
}

/// The sender name stored when nothing else is configured.
pub const DEFAULT_MAIL_FROM_NAME: MailFromName = MailFromName::from_static("AsterYggdrasil");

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
    ///
    /// Each arm is a `const { }` block, so a bundled subject that breaks the subject rules
    /// fails to compile instead of panicking when it is first read. The files end with a line
    /// break, which the constant trims.
    #[must_use]
    pub const fn default_subject(self) -> MailTemplateSubject {
        match self {
            Self::RegisterActivation => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/register_activation.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::ContactChangeConfirmation => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/contact_change_confirmation.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::PasswordReset => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/password_reset.subject.txt").trim_ascii_end(),
                    )
                }
            }
            Self::PasswordResetNotice => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/password_reset_notice.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::ContactChangeNotice => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/contact_change_notice.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::ExternalAuthEmailVerification => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/external_auth_email_verification.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::LoginEmailCode => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/login_email_code.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::UserInvitation => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/user_invitation.subject.txt").trim_ascii_end(),
                    )
                }
            }
            Self::EmailAddressInUse => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/email_address_in_use.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::SignInMethodAdded => {
                const {
                    MailTemplateSubject::from_static(
                        include_str!("mail_templates/sign_in_method_added.subject.txt")
                            .trim_ascii_end(),
                    )
                }
            }
        }
    }

    /// The bundled HTML body, from `mail_templates/`, checked when compiling as
    /// [`Self::default_subject`] is.
    #[must_use]
    pub const fn default_body(self) -> MailTemplateBody {
        match self {
            Self::RegisterActivation => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/register_activation.html").trim_ascii_end(),
                    )
                }
            }
            Self::ContactChangeConfirmation => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/contact_change_confirmation.html")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::PasswordReset => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/password_reset.html").trim_ascii_end(),
                    )
                }
            }
            Self::PasswordResetNotice => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/password_reset_notice.html").trim_ascii_end(),
                    )
                }
            }
            Self::ContactChangeNotice => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/contact_change_notice.html").trim_ascii_end(),
                    )
                }
            }
            Self::ExternalAuthEmailVerification => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/external_auth_email_verification.html")
                            .trim_ascii_end(),
                    )
                }
            }
            Self::LoginEmailCode => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/login_email_code.html").trim_ascii_end(),
                    )
                }
            }
            Self::UserInvitation => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/user_invitation.html").trim_ascii_end(),
                    )
                }
            }
            Self::EmailAddressInUse => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/email_address_in_use.html").trim_ascii_end(),
                    )
                }
            }
            Self::SignInMethodAdded => {
                const {
                    MailTemplateBody::from_static(
                        include_str!("mail_templates/sign_in_method_added.html").trim_ascii_end(),
                    )
                }
            }
        }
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
}

/// The SMTP settings as stored: every setting but the password in Forge's runtime form, and the
/// password sealed. The password is opened only where the SMTP transport is built
/// ([`Self::open`]), so the settings cache never holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailSettings {
    /// Every setting but the password: `smtp_password` is always empty.
    sender: MailRuntimeSettings,
    /// The sealed password.
    smtp_password: SealedSecret,
}

impl MailSettings {
    /// Whether an SMTP host and a from address are set (Forge's rule).
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.sender.is_configured()
    }

    /// Whether a delivery may be attempted: configured, and the username and the password both set
    /// or both unset. Forge's `MailRuntimeSettings::is_ready_for_delivery` rule, with the
    /// password's presence read from the sealed setting instead of the plaintext.
    #[must_use]
    pub fn is_ready_for_delivery(&self) -> bool {
        self.is_configured()
            && self.sender.smtp_username.trim().is_empty()
                == self.smtp_password.envelope().is_none()
    }

    /// The settings a message is addressed with (the from address and name): the password is
    /// never in them.
    #[must_use]
    pub const fn sender(&self) -> &MailRuntimeSettings {
        &self.sender
    }

    /// The settings with the password opened, for building the SMTP transport.
    ///
    /// # Errors
    ///
    /// The [`OpenSecretError`] of a password that does not open with `keys`.
    pub fn open(&self, keys: &SecretKeys) -> Result<MailRuntimeSettings, OpenSecretError> {
        let mut settings = self.sender.clone();
        if let Some(envelope) = self.smtp_password.envelope() {
            settings.smtp_password = keys.open(
                &SealedSecretSubject::Setting(SealedSetting::SmtpPassword),
                envelope.as_str(),
            )?;
        }
        Ok(settings)
    }
}

/// The SMTP settings the stored values give.
///
/// # Errors
/// Returns the [`ConfigReadError`] of a stored value that does not parse.
pub fn build_mail_settings<L>(values: &L) -> Result<MailSettings, ConfigReadError>
where
    L: ConfigValueLookup<Product> + ?Sized,
{
    Ok(MailSettings {
        sender: MailRuntimeSettings {
            smtp_host: MAIL_SMTP_HOST.read(values)?.into_string(),
            smtp_port: MAIL_SMTP_PORT.read(values)?,
            smtp_username: MAIL_SMTP_USERNAME.read(values)?,
            smtp_password: String::new(),
            from_address: MAIL_FROM_ADDRESS.read(values)?.into_string(),
            from_name: MAIL_FROM_NAME.read(values)?.into_string(),
            security: if MAIL_SECURITY.read(values)?.get() {
                MailSecurity::Auto
            } else {
                MailSecurity::Plaintext
            },
        },
        smtp_password: MAIL_SMTP_PASSWORD.read(values)?,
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
