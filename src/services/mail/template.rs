//! Mail template payloads and product-specific render adapters.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::config::{RuntimeConfig, branding, mail, site_url};
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_mail::{
    MailTemplateCatalog, MailTemplateCatalogBuilder, MailTemplateDefinition,
    MailTemplateRegistryError, RenderedMail, TemplateVariableGroup, TemplateVariableSpec,
    escape_html,
};
use aster_forge_mail::{MailTemplateCode, StoredMailPayload};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `register_activation` template, stored as JSON on the
/// outbox row until dispatch.
pub struct RegisterActivationPayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// Single-use activation token; embedded into `verification_url` at
    /// render time.
    pub token: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `contact_change_confirmation` template sent to the new
/// address of an in-flight email change.
pub struct ContactChangeConfirmationPayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// Single-use confirmation token; embedded into `verification_url` at
    /// render time.
    pub token: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `password_reset` template carrying the reset link.
pub struct PasswordResetPayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// Single-use reset token; embedded into `reset_url` at render time.
    pub token: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `password_reset_notice` template sent to the old
/// address after a reset succeeds; carries no link or token.
pub struct PasswordResetNoticePayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `contact_change_notice` template sent to the previous
/// address after an email change is confirmed.
pub struct ContactChangeNoticePayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// Email address the change was made from.
    pub previous_email: String,
    /// Email address now active on the account.
    pub new_email: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `external_auth_email_verification` template: the external sign-in's mail
/// step, sent when the provider vouches for no address. A row queued before the adoption has no
/// `pending` and fails to decode; its link is dead (the pending sign-ins were discarded).
pub struct ExternalAuthEmailVerificationPayload {
    /// Address being verified.
    pub email: String,
    /// The link's secret; embedded into `verification_url` at render time.
    pub token: String,
    /// The pending sign-in's public id; embedded into `verification_url` beside the token, so
    /// the page continues that sign-in.
    pub pending: String,
    /// Display name of the external provider that started the login.
    pub provider_name: String,
    /// The external account (its login, or its id at the provider).
    pub external_account: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
    /// Human-readable validity of the link (e.g. "30 minutes").
    #[serde(default = "default_external_auth_expires_in")]
    pub expires_in: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `login_email_code` template carrying a one-time login
/// code.
pub struct LoginEmailCodePayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// One-time login code the user types back into the app.
    pub code: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
    /// Human-readable validity of the code (e.g. "10 minutes").
    #[serde(default = "default_login_email_code_expires_in")]
    pub expires_in: String,
    /// BCP-47-ish language tag placed in the HTML `lang` attribute;
    /// invalid values fall back to `en`.
    #[serde(default = "default_mail_template_lang")]
    pub lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `user_invitation` template sent to a new invitee.
pub struct UserInvitationPayload {
    /// Address the invitation was sent to.
    pub email: String,
    /// Pre-built accept URL (token already embedded by the caller).
    pub invitation_url: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
    /// Human-readable validity of the invitation (e.g. "7 days").
    #[serde(default = "default_user_invitation_expires_in")]
    pub expires_in: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `sign_in_method_added` template: an external provider's account was linked
/// to the account, a new way to sign in. It carries no link.
pub struct SignInMethodAddedPayload {
    /// Account username shown in the greeting.
    pub username: String,
    /// The provider's name, as the administrator labelled it.
    pub provider_name: String,
    /// The external account (its login, or its id at the provider).
    pub external_account: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

/// The two halves of the mail step's link: the pending sign-in it continues and its secret.
#[derive(Debug, Clone, Copy)]
pub struct ExternalMailStepLink<'a> {
    /// The pending sign-in's public id.
    pub pending: &'a str,
    /// The link's secret.
    pub token: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Typed payload for every product mail template; serialized into the outbox
/// row and decoded again at dispatch time.
pub enum MailTemplatePayload {
    /// Account activation link for a freshly registered user.
    RegisterActivation(RegisterActivationPayload),
    /// Confirmation link sent to the new address of an email change.
    ContactChangeConfirmation(ContactChangeConfirmationPayload),
    /// Password reset link.
    PasswordReset(PasswordResetPayload),
    /// Notice that a password reset completed (no links).
    PasswordResetNotice(PasswordResetNoticePayload),
    /// Notice sent to the previous address after an email change confirms.
    ContactChangeNotice(ContactChangeNoticePayload),
    /// Verification link for an external auth login missing a verified email.
    ExternalAuthEmailVerification(ExternalAuthEmailVerificationPayload),
    /// One-time login code.
    LoginEmailCode(LoginEmailCodePayload),
    /// Invitation to join the site.
    UserInvitation(UserInvitationPayload),
    /// Notice of a new way to sign in (no link).
    SignInMethodAdded(SignInMethodAddedPayload),
}

impl MailTemplatePayload {
    /// Builds the register activation payload for the outbox.
    pub fn register_activation(username: &str, token: &str, site_name: &str) -> Self {
        Self::RegisterActivation(RegisterActivationPayload {
            username: username.to_string(),
            token: token.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the email-change confirmation payload for the outbox.
    pub fn contact_change_confirmation(username: &str, token: &str, site_name: &str) -> Self {
        Self::ContactChangeConfirmation(ContactChangeConfirmationPayload {
            username: username.to_string(),
            token: token.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the password reset payload for the outbox.
    pub fn password_reset(username: &str, token: &str, site_name: &str) -> Self {
        Self::PasswordReset(PasswordResetPayload {
            username: username.to_string(),
            token: token.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the post-reset notice payload for the outbox.
    pub fn password_reset_notice(username: &str, site_name: &str) -> Self {
        Self::PasswordResetNotice(PasswordResetNoticePayload {
            username: username.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the post-change notice payload for the outbox.
    pub fn contact_change_notice(
        username: &str,
        previous_email: &str,
        new_email: &str,
        site_name: &str,
    ) -> Self {
        Self::ContactChangeNotice(ContactChangeNoticePayload {
            username: username.to_string(),
            previous_email: previous_email.to_string(),
            new_email: new_email.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the external auth email verification payload for the outbox.
    pub fn external_auth_email_verification(
        email: &str,
        link: ExternalMailStepLink<'_>,
        provider_name: &str,
        external_account: &str,
        site_name: &str,
        expires_in: &str,
    ) -> Self {
        Self::ExternalAuthEmailVerification(ExternalAuthEmailVerificationPayload {
            email: email.to_string(),
            token: link.token.to_string(),
            pending: link.pending.to_string(),
            provider_name: provider_name.to_string(),
            external_account: external_account.to_string(),
            site_name: site_name.to_string(),
            expires_in: expires_in.to_string(),
        })
    }

    /// Builds the one-time login code payload for the outbox.
    pub fn login_email_code(username: &str, code: &str, site_name: &str, expires_in: &str) -> Self {
        Self::LoginEmailCode(LoginEmailCodePayload {
            username: username.to_string(),
            code: code.to_string(),
            site_name: site_name.to_string(),
            expires_in: expires_in.to_string(),
            lang: default_mail_template_lang(),
        })
    }

    /// Builds the user invitation payload for the outbox.
    pub fn user_invitation(
        email: &str,
        invitation_url: &str,
        site_name: &str,
        expires_in: &str,
    ) -> Self {
        Self::UserInvitation(UserInvitationPayload {
            email: email.to_string(),
            invitation_url: invitation_url.to_string(),
            site_name: site_name.to_string(),
            expires_in: expires_in.to_string(),
        })
    }

    /// Builds the notice of a new way to sign in for the outbox.
    pub fn sign_in_method_added(
        username: &str,
        provider_name: &str,
        external_account: &str,
        site_name: &str,
    ) -> Self {
        Self::SignInMethodAdded(SignInMethodAddedPayload {
            username: username.to_string(),
            provider_name: provider_name.to_string(),
            external_account: external_account.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Template code this payload renders under.
    pub fn template_code(&self) -> MailTemplateCode {
        match self {
            Self::RegisterActivation(_) => MailTemplateCode::RegisterActivation,
            Self::ContactChangeConfirmation(_) => MailTemplateCode::ContactChangeConfirmation,
            Self::PasswordReset(_) => MailTemplateCode::PasswordReset,
            Self::PasswordResetNotice(_) => MailTemplateCode::PasswordResetNotice,
            Self::ContactChangeNotice(_) => MailTemplateCode::ContactChangeNotice,
            Self::ExternalAuthEmailVerification(_) => {
                MailTemplateCode::ExternalAuthEmailVerification
            }
            Self::LoginEmailCode(_) => MailTemplateCode::LoginEmailCode,
            Self::UserInvitation(_) => MailTemplateCode::UserInvitation,
            Self::SignInMethodAdded(_) => MailTemplateCode::SignInMethodAdded,
        }
    }

    /// Serializes the typed payload into the JSON stored on an outbox row.
    pub fn to_stored(&self) -> Result<StoredMailPayload> {
        match self {
            Self::RegisterActivation(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::ContactChangeConfirmation(payload) => {
                serialize_payload(payload).map(StoredMailPayload)
            }
            Self::PasswordReset(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::PasswordResetNotice(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::ContactChangeNotice(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::ExternalAuthEmailVerification(payload) => {
                serialize_payload(payload).map(StoredMailPayload)
            }
            Self::LoginEmailCode(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::UserInvitation(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::SignInMethodAdded(payload) => serialize_payload(payload).map(StoredMailPayload),
        }
    }

    /// Decodes a stored outbox payload back into the typed variant selected
    /// by `template_code`; fails when the stored JSON does not match.
    pub fn from_stored(
        template_code: MailTemplateCode,
        payload: &StoredMailPayload,
    ) -> Result<Self> {
        match template_code {
            MailTemplateCode::RegisterActivation => Ok(Self::RegisterActivation(
                deserialize_payload(template_code, payload.as_ref())?,
            )),
            MailTemplateCode::ContactChangeConfirmation => Ok(Self::ContactChangeConfirmation(
                deserialize_payload(template_code, payload.as_ref())?,
            )),
            MailTemplateCode::PasswordReset => Ok(Self::PasswordReset(deserialize_payload(
                template_code,
                payload.as_ref(),
            )?)),
            MailTemplateCode::PasswordResetNotice => Ok(Self::PasswordResetNotice(
                deserialize_payload(template_code, payload.as_ref())?,
            )),
            MailTemplateCode::ContactChangeNotice => Ok(Self::ContactChangeNotice(
                deserialize_payload(template_code, payload.as_ref())?,
            )),
            MailTemplateCode::ExternalAuthEmailVerification => {
                Ok(Self::ExternalAuthEmailVerification(deserialize_payload(
                    template_code,
                    payload.as_ref(),
                )?))
            }
            MailTemplateCode::LoginEmailCode => Ok(Self::LoginEmailCode(deserialize_payload(
                template_code,
                payload.as_ref(),
            )?)),
            MailTemplateCode::UserInvitation => Ok(Self::UserInvitation(deserialize_payload(
                template_code,
                payload.as_ref(),
            )?)),
            MailTemplateCode::SignInMethodAdded => Ok(Self::SignInMethodAdded(
                deserialize_payload(template_code, payload.as_ref())?,
            )),
        }
    }
}

const USERNAME_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "username",
    "settings_template_variable_username_label",
    "settings_template_variable_username_desc",
);
const EMAIL_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "email",
    "settings_template_variable_email_label",
    "settings_template_variable_email_desc",
);
const VERIFICATION_URL_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "verification_url",
    "settings_template_variable_verification_url_label",
    "settings_template_variable_verification_url_desc",
);
const RESET_URL_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "reset_url",
    "settings_template_variable_reset_url_label",
    "settings_template_variable_reset_url_desc",
);
const SITE_NAME_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "site_name",
    "settings_template_variable_site_name_label",
    "settings_template_variable_site_name_desc",
);
const PREVIOUS_EMAIL_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "previous_email",
    "settings_template_variable_previous_email_label",
    "settings_template_variable_previous_email_desc",
);
const NEW_EMAIL_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "new_email",
    "settings_template_variable_new_email_label",
    "settings_template_variable_new_email_desc",
);
const PROVIDER_NAME_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "provider_name",
    "settings_template_variable_provider_name_label",
    "settings_template_variable_provider_name_desc",
);
const EXTERNAL_ACCOUNT_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "external_account",
    "settings_template_variable_external_account_label",
    "settings_template_variable_external_account_desc",
);
const EXPIRES_IN_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "expires_in",
    "settings_template_variable_expires_in_label",
    "settings_template_variable_expires_in_desc",
);
const CODE_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "code",
    "settings_template_variable_code_label",
    "settings_template_variable_code_desc",
);
const LANG_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "lang",
    "settings_template_variable_lang_label",
    "settings_template_variable_lang_desc",
);
const INVITATION_URL_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "invitation_url",
    "settings_template_variable_invitation_url_label",
    "settings_template_variable_invitation_url_desc",
);

const REGISTER_ACTIVATION_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    VERIFICATION_URL_VARIABLE,
    SITE_NAME_VARIABLE,
];
const CONTACT_CHANGE_CONFIRMATION_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    VERIFICATION_URL_VARIABLE,
    SITE_NAME_VARIABLE,
];
const PASSWORD_RESET_VARIABLES: &[TemplateVariableSpec] =
    &[USERNAME_VARIABLE, RESET_URL_VARIABLE, SITE_NAME_VARIABLE];
const PASSWORD_RESET_NOTICE_VARIABLES: &[TemplateVariableSpec] =
    &[USERNAME_VARIABLE, SITE_NAME_VARIABLE];
const CONTACT_CHANGE_NOTICE_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    PREVIOUS_EMAIL_VARIABLE,
    NEW_EMAIL_VARIABLE,
    SITE_NAME_VARIABLE,
];
const EXTERNAL_AUTH_EMAIL_VERIFICATION_VARIABLES: &[TemplateVariableSpec] = &[
    EMAIL_VARIABLE,
    VERIFICATION_URL_VARIABLE,
    PROVIDER_NAME_VARIABLE,
    EXTERNAL_ACCOUNT_VARIABLE,
    SITE_NAME_VARIABLE,
    EXPIRES_IN_VARIABLE,
];
const LOGIN_EMAIL_CODE_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    CODE_VARIABLE,
    SITE_NAME_VARIABLE,
    EXPIRES_IN_VARIABLE,
    LANG_VARIABLE,
];
const USER_INVITATION_VARIABLES: &[TemplateVariableSpec] = &[
    EMAIL_VARIABLE,
    INVITATION_URL_VARIABLE,
    SITE_NAME_VARIABLE,
    EXPIRES_IN_VARIABLE,
];
const SIGN_IN_METHOD_ADDED_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    PROVIDER_NAME_VARIABLE,
    EXTERNAL_ACCOUNT_VARIABLE,
    SITE_NAME_VARIABLE,
];

const MAIL_TEMPLATE_DEFINITIONS: &[MailTemplateDefinition] = &[
    MailTemplateDefinition::new(
        "register_activation",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_register_activation",
        REGISTER_ACTIVATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "contact_change_confirmation",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_contact_change_confirmation",
        CONTACT_CHANGE_CONFIRMATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "password_reset",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_password_reset",
        PASSWORD_RESET_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "password_reset_notice",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_password_reset_notice",
        PASSWORD_RESET_NOTICE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "contact_change_notice",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_contact_change_notice",
        CONTACT_CHANGE_NOTICE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "external_auth_email_verification",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_external_auth_email_verification",
        EXTERNAL_AUTH_EMAIL_VERIFICATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "login_email_code",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_login_email_code",
        LOGIN_EMAIL_CODE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "user_invitation",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_user_invitation",
        USER_INVITATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        "sign_in_method_added",
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_sign_in_method_added",
        SIGN_IN_METHOD_ADDED_VARIABLES,
    ),
];

/// Registers every product template definition (code, config category, and
/// variable list) into the shared mail template catalog.
pub fn register_mail_templates(builder: &mut MailTemplateCatalogBuilder) {
    builder.register_all(MAIL_TEMPLATE_DEFINITIONS);
}

fn mail_template_catalog() -> Result<&'static MailTemplateCatalog> {
    static CATALOG: OnceLock<std::result::Result<MailTemplateCatalog, MailTemplateRegistryError>> =
        OnceLock::new();
    CATALOG
        .get_or_init(|| MailTemplateCatalog::from_registrars(&[register_mail_templates]))
        .as_ref()
        .map_err(|error| {
            AsterError::internal_error(format!("invalid mail template registry: {error}"))
        })
}

/// Verifies the built-in template catalog is internally consistent
/// (definitions, variables, codes); called at startup.
pub fn validate_template_registry() -> Result<()> {
    mail_template_catalog().map(|_| ())
}

/// Lists the template-variable groups exposed in admin settings so custom
/// templates know which placeholders are available per template.
pub fn list_template_variable_groups() -> Result<Vec<TemplateVariableGroup>> {
    Ok(mail_template_catalog()?.variable_groups())
}

/// Renders an outbox row's stored payload into subject, HTML, and text bodies
/// using the runtime-configured template, building verification/reset links
/// from the payload token. HTML values are escaped; text values are not.
pub fn render(
    runtime_config: &RuntimeConfig,
    template_code: MailTemplateCode,
    payload: &StoredMailPayload,
) -> Result<RenderedMail> {
    let placeholders = match MailTemplatePayload::from_stored(template_code, payload)? {
        MailTemplatePayload::RegisterActivation(payload) => {
            let verification_url = app_link(runtime_config, "/activate", &payload.token);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("verification_url", verification_url.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("verification_url", escape_html(&verification_url)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::ContactChangeConfirmation(payload) => {
            let verification_url = app_link(runtime_config, "/confirm-email", &payload.token);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("verification_url", verification_url.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("verification_url", escape_html(&verification_url)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::PasswordReset(payload) => {
            let reset_url = app_link(runtime_config, "/reset-password", &payload.token);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("reset_url", reset_url.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("reset_url", escape_html(&reset_url)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::PasswordResetNotice(payload) => placeholder_set(
            vec![
                ("username", payload.username.clone()),
                ("site_name", payload.site_name.clone()),
            ],
            vec![
                ("username", escape_html(&payload.username)),
                ("site_name", escape_html(&payload.site_name)),
            ],
        ),
        MailTemplatePayload::ContactChangeNotice(payload) => placeholder_set(
            vec![
                ("username", payload.username.clone()),
                ("previous_email", payload.previous_email.clone()),
                ("new_email", payload.new_email.clone()),
                ("site_name", payload.site_name.clone()),
            ],
            vec![
                ("username", escape_html(&payload.username)),
                ("previous_email", escape_html(&payload.previous_email)),
                ("new_email", escape_html(&payload.new_email)),
                ("site_name", escape_html(&payload.site_name)),
            ],
        ),
        MailTemplatePayload::ExternalAuthEmailVerification(payload) => {
            let verification_url = external_auth_email_verification_link(
                runtime_config,
                ExternalMailStepLink {
                    pending: &payload.pending,
                    token: &payload.token,
                },
            );
            placeholder_set(
                vec![
                    ("email", payload.email.clone()),
                    ("verification_url", verification_url.clone()),
                    ("provider_name", payload.provider_name.clone()),
                    ("external_account", payload.external_account.clone()),
                    ("site_name", payload.site_name.clone()),
                    ("expires_in", payload.expires_in.clone()),
                ],
                vec![
                    ("email", escape_html(&payload.email)),
                    ("verification_url", escape_html(&verification_url)),
                    ("provider_name", escape_html(&payload.provider_name)),
                    ("external_account", escape_html(&payload.external_account)),
                    ("site_name", escape_html(&payload.site_name)),
                    ("expires_in", escape_html(&payload.expires_in)),
                ],
            )
        }
        MailTemplatePayload::LoginEmailCode(payload) => placeholder_set(
            vec![
                ("username", payload.username.clone()),
                ("code", payload.code.clone()),
                ("site_name", payload.site_name.clone()),
                ("expires_in", payload.expires_in.clone()),
                ("lang", normalize_mail_template_lang(&payload.lang)),
            ],
            vec![
                ("username", escape_html(&payload.username)),
                ("code", escape_html(&payload.code)),
                ("site_name", escape_html(&payload.site_name)),
                ("expires_in", escape_html(&payload.expires_in)),
                (
                    "lang",
                    escape_html(&normalize_mail_template_lang(&payload.lang)),
                ),
            ],
        ),
        MailTemplatePayload::SignInMethodAdded(payload) => placeholder_set(
            vec![
                ("username", payload.username.clone()),
                ("provider_name", payload.provider_name.clone()),
                ("external_account", payload.external_account.clone()),
                ("site_name", payload.site_name.clone()),
            ],
            vec![
                ("username", escape_html(&payload.username)),
                ("provider_name", escape_html(&payload.provider_name)),
                ("external_account", escape_html(&payload.external_account)),
                ("site_name", escape_html(&payload.site_name)),
            ],
        ),
        MailTemplatePayload::UserInvitation(payload) => placeholder_set(
            vec![
                ("email", payload.email.clone()),
                ("invitation_url", payload.invitation_url.clone()),
                ("site_name", payload.site_name.clone()),
                ("expires_in", payload.expires_in.clone()),
            ],
            vec![
                ("email", escape_html(&payload.email)),
                ("invitation_url", escape_html(&payload.invitation_url)),
                ("site_name", escape_html(&payload.site_name)),
                ("expires_in", escape_html(&payload.expires_in)),
            ],
        ),
    };

    Ok(aster_forge_mail::render_template(
        &mail::template_subject(runtime_config, template_code),
        &mail::template_html(runtime_config, template_code),
        &placeholders,
    ))
}

fn serialize_payload<T: Serialize>(payload: &T) -> Result<String> {
    serde_json::to_string(payload).map_aster_err_ctx(
        "failed to serialize mail payload",
        AsterError::internal_error,
    )
}

fn default_site_name() -> String {
    branding::DEFAULT_BRANDING_TITLE.to_string()
}

fn default_external_auth_expires_in() -> String {
    "30 minutes".to_string()
}

fn default_login_email_code_expires_in() -> String {
    "10 minutes".to_string()
}

fn default_user_invitation_expires_in() -> String {
    "7 days".to_string()
}

fn default_mail_template_lang() -> String {
    "en".to_string()
}

fn normalize_mail_template_lang(value: &str) -> String {
    let normalized = value.trim();
    if normalized.is_empty()
        || !normalized
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return default_mail_template_lang();
    }
    normalized.to_string()
}

fn deserialize_payload<T: DeserializeOwned>(
    template_code: MailTemplateCode,
    payload_json: &str,
) -> Result<T> {
    serde_json::from_str(payload_json).map_aster_err_ctx(
        &format!("failed to decode {} mail payload", template_code.as_str()),
        AsterError::internal_error,
    )
}

/// The app page a mailed link opens, with the link's secret: `/activate` (activation, with the
/// password), `/reset-password` and `/confirm-email` (an email change). The page posts the secret
/// to the matching `/api/v1/auth/...` route.
fn app_link(runtime_config: &RuntimeConfig, page: &str, token: &str) -> String {
    site_url::public_app_url_or_path(
        runtime_config,
        &crate::config::frontend::app_path(&format!("{page}?token={}", urlencoding::encode(token))),
    )
}

/// The mail step's page: it continues the pending sign-in in the browser that started it.
fn external_auth_email_verification_link(
    runtime_config: &RuntimeConfig,
    link: ExternalMailStepLink<'_>,
) -> String {
    site_url::public_app_url_or_path(
        runtime_config,
        &crate::config::frontend::app_path(&format!(
            "{EXTERNAL_MAIL_STEP_PAGE}?pending={}&token={}",
            urlencoding::encode(link.pending),
            urlencoding::encode(link.token)
        )),
    )
}

/// The app page the mail step's link opens (under the app's base path).
pub const EXTERNAL_MAIL_STEP_PAGE: &str = "/external-auth/confirm-email";

/// A validity for a mail ("15 minutes", "7 days"): whole days or hours when exact, otherwise
/// minutes rounded up, seconds under a minute; at least one second.
pub fn format_mail_duration_seconds(total_secs: i64) -> String {
    let total_secs = total_secs.max(1);
    let (value, unit) = if total_secs >= 86_400 && total_secs % 86_400 == 0 {
        (total_secs / 86_400, "day")
    } else if total_secs >= 3_600 && total_secs % 3_600 == 0 {
        (total_secs / 3_600, "hour")
    } else if total_secs >= 60 {
        ((total_secs + 59) / 60, "minute")
    } else {
        (total_secs, "second")
    };
    let suffix = if value == 1 { "" } else { "s" };
    format!("{value} {unit}{suffix}")
}

type PlaceholderSet = aster_forge_mail::TemplatePlaceholderSet;

fn placeholder_set(
    text_values: Vec<(&'static str, String)>,
    html_values: Vec<(&'static str, String)>,
) -> PlaceholderSet {
    PlaceholderSet::new(text_values, html_values)
}

#[cfg(test)]
mod tests {
    use super::{
        MailTemplateCode, MailTemplatePayload, list_template_variable_groups, render,
        validate_template_registry,
    };
    use crate::config::RuntimeConfig;
    use crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE;
    use aster_forge_db::system_config;
    use chrono::Utc;

    fn config_model(key: &str, value: &str) -> system_config::Model {
        system_config::Model {
            id: 1,
            key: key.to_string(),
            value: value.to_string(),
            value_type: aster_forge_config::system::ConfigValueType::Multiline,
            requires_restart: false,
            is_sensitive: false,
            source: aster_forge_config::system::ConfigSource::System,
            visibility: aster_forge_config::system::ConfigVisibility::Private,
            namespace: String::new(),
            category: CONFIG_CATEGORY_MAIL_TEMPLATE.to_string(),
            description: "test".to_string(),
            updated_at: Utc::now(),
            updated_by: None,
        }
    }

    #[test]
    fn render_password_reset_links_into_the_app() {
        let runtime_config = RuntimeConfig::new();
        let payload = MailTemplatePayload::password_reset("steve", "token-123", "Skins");
        let stored = payload.to_stored().unwrap();
        let rendered = render(&runtime_config, MailTemplateCode::PasswordReset, &stored).unwrap();

        assert!(
            rendered
                .text_body
                .contains("/app/reset-password?token=token-123"),
            "{}",
            rendered.text_body
        );
    }

    #[test]
    fn render_sign_in_method_added_names_the_provider_and_escapes_html() {
        let payload = MailTemplatePayload::sign_in_method_added("steve", "A&B", "<x>", "Skins");
        let stored = payload.to_stored().unwrap();
        let code = MailTemplateCode::SignInMethodAdded;
        let rendered = render(&RuntimeConfig::new(), code, &stored).unwrap();

        assert!(rendered.html_body.contains("A&amp;B") && rendered.html_body.contains("&lt;x&gt;"));
        assert!(rendered.text_body.contains("A&B") && rendered.text_body.contains("<x>"));
        assert!(!rendered.html_body.contains("{{"), "{}", rendered.html_body);
    }

    #[test]
    fn render_register_activation_builds_link_and_escapes_html() {
        let runtime_config = RuntimeConfig::new();
        let payload = MailTemplatePayload::register_activation("A&B", "token-123", "Drive & Files");
        let stored = payload.to_stored().unwrap();
        let rendered = render(
            &runtime_config,
            MailTemplateCode::RegisterActivation,
            &stored,
        )
        .unwrap();

        assert!(
            rendered.text_body.contains("/app/activate?token=token-123"),
            "{}",
            rendered.text_body
        );
        assert!(rendered.html_body.starts_with("<!doctype html>"));
        assert!(rendered.html_body.contains("A&amp;B"));
        assert!(rendered.html_body.contains("Drive &amp; Files"));
        assert!(rendered.subject.contains("Drive & Files"));
    }

    #[test]
    fn render_external_auth_email_verification_builds_link_and_escapes_html() {
        let runtime_config = RuntimeConfig::new();
        let link = super::ExternalMailStepLink {
            pending: "pending-1",
            token: "token-123",
        };
        let payload = MailTemplatePayload::external_auth_email_verification(
            "oidc+user@example.com",
            link,
            "Acme <SSO>",
            "octo&cat",
            "Drive & Files",
            "30 minutes",
        );
        let stored = payload.to_stored().unwrap();
        let rendered = render(
            &runtime_config,
            MailTemplateCode::ExternalAuthEmailVerification,
            &stored,
        )
        .unwrap();

        assert!(
            rendered
                .text_body
                .contains("/app/external-auth/confirm-email?pending=pending-1&token=token-123"),
            "{}",
            rendered.text_body
        );
        assert!(rendered.html_body.contains("octo&amp;cat"));
        assert!(rendered.html_body.contains("oidc+user@example.com"));
        assert!(rendered.html_body.contains("Acme &lt;SSO&gt;"));
        assert!(rendered.html_body.contains("Drive &amp; Files"));
        assert!(rendered.html_body.contains("30 minutes"));
        assert!(rendered.subject.contains("Drive & Files"));
        assert!(rendered.text_body.contains("Acme <SSO>"));
    }

    #[test]
    fn external_auth_email_verification_variables_exclude_username() {
        validate_template_registry().unwrap();
        let groups = list_template_variable_groups().unwrap();
        let group = groups
            .iter()
            .find(|group| group.template_code == "external_auth_email_verification")
            .expect("external auth email verification variable group should exist");
        let tokens = group
            .variables
            .iter()
            .map(|variable| variable.token.as_str())
            .collect::<Vec<_>>();

        assert_eq!(
            tokens,
            vec![
                "{{email}}",
                "{{verification_url}}",
                "{{provider_name}}",
                "{{site_name}}",
                "{{expires_in}}",
            ]
        );
        assert!(!tokens.contains(&"{{username}}"));
    }

    #[test]
    fn render_login_email_code_sets_default_html_lang() {
        let runtime_config = RuntimeConfig::new();
        let payload = MailTemplatePayload::login_email_code(
            "Alice",
            "12345678",
            "Drive & Files",
            "5 minutes",
        );
        let stored = payload.to_stored().unwrap();
        let rendered = render(&runtime_config, MailTemplateCode::LoginEmailCode, &stored).unwrap();

        assert!(rendered.html_body.contains("<html lang=\"en\">"));
        assert!(rendered.html_body.contains("12345678"));
    }

    #[test]
    fn all_mail_template_variable_groups_include_site_name() {
        for group in list_template_variable_groups().unwrap() {
            assert!(
                group
                    .variables
                    .iter()
                    .any(|variable| variable.token == "{{site_name}}"),
                "{} should expose site_name",
                group.template_code
            );
        }
    }

    #[test]
    fn stored_mail_payload_round_trips_with_template_code() {
        let payload = MailTemplatePayload::contact_change_notice(
            "Alice",
            "old@example.com",
            "new@example.com",
            "AsterYggdrasil",
        );
        let stored = payload.to_stored().unwrap();

        let decoded =
            MailTemplatePayload::from_stored(MailTemplateCode::ContactChangeNotice, &stored)
                .unwrap();

        assert_eq!(decoded, payload);
    }

    #[test]
    fn html_to_text_generates_multiline_fallback() {
        let html = "<p>Hello &amp; welcome</p><p><a href=\"https://example.com\">https://example.com</a></p>";

        assert_eq!(
            aster_forge_mail::html_to_text(html),
            "Hello & welcome\nhttps://example.com"
        );
    }

    #[test]
    fn html_to_text_ignores_head_content() {
        let html = "<!doctype html><html><head><title>Ignore me</title><style>.note { color: red; }</style></head><body><p>Hello</p></body></html>";

        assert_eq!(aster_forge_mail::html_to_text(html), "Hello");
    }

    #[test]
    fn render_keeps_existing_full_html_documents() {
        let runtime_config = RuntimeConfig::new();
        runtime_config.apply(config_model(
            crate::config::definitions::MAIL_TEMPLATE_PASSWORD_RESET_HTML.key(),
            "<!doctype html><html><body><p>Hello {{username}}</p></body></html>",
        ));

        let payload = MailTemplatePayload::password_reset("Alice", "token-123", "AsterYggdrasil");
        let stored = payload.to_stored().unwrap();
        let rendered = render(&runtime_config, MailTemplateCode::PasswordReset, &stored).unwrap();

        assert_eq!(rendered.html_body.matches("<html").count(), 1);
        assert!(rendered.html_body.contains("<p>Hello Alice</p>"));
    }
}
