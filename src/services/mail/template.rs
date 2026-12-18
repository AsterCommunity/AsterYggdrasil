//! Mail template payloads and product-specific render adapters.

use std::sync::OnceLock;

use aster_yggdrasil_model::entities::account_profile;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::config::mail::MailTemplate;
use crate::config::{RuntimeConfig, branding};
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_mail::StoredMailPayload;
use aster_forge_mail::{
    MailTemplateCatalog, MailTemplateCatalogBuilder, MailTemplateCatalogError,
    MailTemplateDefinition, RenderedMail, TemplateVariableGroup, TemplateVariableSpec,
};
use aster_forge_utils::html::escape_html;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `register_activation` template, stored as JSON on the
/// outbox row until dispatch.
pub struct RegisterActivationPayload {
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
    /// Account username, named in the "your username is" line.
    pub username: String,
    /// The activation link (`verification_url`): Forge's URL of the activation page, its secret
    /// in the fragment.
    pub url: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `contact_change_confirmation` template sent to the new
/// address of an in-flight email change.
pub struct ContactChangeConfirmationPayload {
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
    /// Account username shown in the greeting.
    pub username: String,
    /// The confirmation link (`verification_url`): Forge's URL of the confirmation page, its
    /// secret in the fragment.
    pub url: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `password_reset` template carrying the reset link.
pub struct PasswordResetPayload {
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
    /// Account username shown in the greeting.
    pub username: String,
    /// The reset link (`reset_url`): Forge's URL of the reset page, its secret in the fragment.
    pub url: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `password_reset_notice` template sent to the old
/// address after a reset succeeds; carries no link or token.
pub struct PasswordResetNoticePayload {
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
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
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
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
/// `verification_url` and fails to decode; its link is dead (the pending sign-ins were
/// discarded).
pub struct ExternalAuthEmailVerificationPayload {
    /// Address being verified.
    pub email: String,
    /// The link Forge built: the mail step's page, with the secret and the pending sign-in in its
    /// fragment.
    pub verification_url: String,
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
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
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
    /// The invitation link (`invitation_url`): Forge's URL of the invitation page, its secret in
    /// the fragment.
    pub url: String,
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
    /// Human-readable validity of the invitation (e.g. "7 days").
    #[serde(default = "default_user_invitation_expires_in")]
    pub expires_in: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `email_address_in_use` template, sent to the owner of an address someone
/// tried to change their account's address to. It names neither account.
pub struct EmailAddressInUsePayload {
    /// Branding title; falls back to the default title when absent.
    #[serde(default = "default_site_name")]
    pub site_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
/// Variables for the `sign_in_method_added` template: an external provider's account was linked
/// to the account, a new way to sign in. It carries no link.
pub struct SignInMethodAddedPayload {
    /// Name the greeting uses: the profile's display name, else `username`.
    #[serde(default)]
    pub display_name: String,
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
    /// Notice that an address is already in use (no account named).
    EmailAddressInUse(EmailAddressInUsePayload),
    /// Notice of a new way to sign in (no link).
    SignInMethodAdded(SignInMethodAddedPayload),
}

impl MailTemplatePayload {
    /// Builds the register activation payload for the outbox.
    pub fn register_activation(
        display_name: &str,
        username: &str,
        url: &str,
        site_name: &str,
    ) -> Self {
        Self::RegisterActivation(RegisterActivationPayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            url: url.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the email-change confirmation payload for the outbox.
    pub fn contact_change_confirmation(
        display_name: &str,
        username: &str,
        url: &str,
        site_name: &str,
    ) -> Self {
        Self::ContactChangeConfirmation(ContactChangeConfirmationPayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            url: url.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the password reset payload for the outbox.
    pub fn password_reset(display_name: &str, username: &str, url: &str, site_name: &str) -> Self {
        Self::PasswordReset(PasswordResetPayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            url: url.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the post-reset notice payload for the outbox.
    pub fn password_reset_notice(display_name: &str, username: &str, site_name: &str) -> Self {
        Self::PasswordResetNotice(PasswordResetNoticePayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the post-change notice payload for the outbox.
    pub fn contact_change_notice(
        display_name: &str,
        username: &str,
        previous_email: &str,
        new_email: &str,
        site_name: &str,
    ) -> Self {
        Self::ContactChangeNotice(ContactChangeNoticePayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            previous_email: previous_email.to_string(),
            new_email: new_email.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// Builds the external auth email verification payload for the outbox.
    pub fn external_auth_email_verification(
        email: &str,
        verification_url: &str,
        provider_name: &str,
        external_account: &str,
        site_name: &str,
        expires_in: &str,
    ) -> Self {
        Self::ExternalAuthEmailVerification(ExternalAuthEmailVerificationPayload {
            email: email.to_string(),
            verification_url: verification_url.to_string(),
            provider_name: provider_name.to_string(),
            external_account: external_account.to_string(),
            site_name: site_name.to_string(),
            expires_in: expires_in.to_string(),
        })
    }

    /// Builds the one-time login code payload for the outbox.
    pub fn login_email_code(
        display_name: &str,
        username: &str,
        code: &str,
        site_name: &str,
        expires_in: &str,
    ) -> Self {
        Self::LoginEmailCode(LoginEmailCodePayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            code: code.to_string(),
            site_name: site_name.to_string(),
            expires_in: expires_in.to_string(),
            lang: default_mail_template_lang(),
        })
    }

    /// Builds the user invitation payload for the outbox.
    pub fn user_invitation(email: &str, url: &str, site_name: &str, expires_in: &str) -> Self {
        Self::UserInvitation(UserInvitationPayload {
            email: email.to_string(),
            url: url.to_string(),
            site_name: site_name.to_string(),
            expires_in: expires_in.to_string(),
        })
    }

    /// Builds the address-in-use notice payload for the outbox.
    pub fn email_address_in_use(site_name: &str) -> Self {
        Self::EmailAddressInUse(EmailAddressInUsePayload {
            site_name: site_name.to_string(),
        })
    }

    /// Builds the notice of a new way to sign in for the outbox.
    pub fn sign_in_method_added(
        display_name: &str,
        username: &str,
        provider_name: &str,
        external_account: &str,
        site_name: &str,
    ) -> Self {
        Self::SignInMethodAdded(SignInMethodAddedPayload {
            display_name: display_name.to_string(),
            username: username.to_string(),
            provider_name: provider_name.to_string(),
            external_account: external_account.to_string(),
            site_name: site_name.to_string(),
        })
    }

    /// The template this payload renders under.
    pub const fn template(&self) -> MailTemplate {
        match self {
            Self::RegisterActivation(_) => MailTemplate::RegisterActivation,
            Self::ContactChangeConfirmation(_) => MailTemplate::ContactChangeConfirmation,
            Self::PasswordReset(_) => MailTemplate::PasswordReset,
            Self::PasswordResetNotice(_) => MailTemplate::PasswordResetNotice,
            Self::ContactChangeNotice(_) => MailTemplate::ContactChangeNotice,
            Self::ExternalAuthEmailVerification(_) => MailTemplate::ExternalAuthEmailVerification,
            Self::LoginEmailCode(_) => MailTemplate::LoginEmailCode,
            Self::UserInvitation(_) => MailTemplate::UserInvitation,
            Self::EmailAddressInUse(_) => MailTemplate::EmailAddressInUse,
            Self::SignInMethodAdded(_) => MailTemplate::SignInMethodAdded,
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
            Self::EmailAddressInUse(payload) => serialize_payload(payload).map(StoredMailPayload),
            Self::SignInMethodAdded(payload) => serialize_payload(payload).map(StoredMailPayload),
        }
    }

    /// Decodes a stored outbox payload back into the typed variant selected
    /// by `template`; fails when the stored JSON does not match.
    pub fn from_stored(template: MailTemplate, payload: &StoredMailPayload) -> Result<Self> {
        match template {
            MailTemplate::RegisterActivation => Ok(Self::RegisterActivation(deserialize_payload(
                template,
                payload.as_ref(),
            )?)),
            MailTemplate::ContactChangeConfirmation => Ok(Self::ContactChangeConfirmation(
                deserialize_payload(template, payload.as_ref())?,
            )),
            MailTemplate::PasswordReset => Ok(Self::PasswordReset(deserialize_payload(
                template,
                payload.as_ref(),
            )?)),
            MailTemplate::PasswordResetNotice => Ok(Self::PasswordResetNotice(
                deserialize_payload(template, payload.as_ref())?,
            )),
            MailTemplate::ContactChangeNotice => Ok(Self::ContactChangeNotice(
                deserialize_payload(template, payload.as_ref())?,
            )),
            MailTemplate::ExternalAuthEmailVerification => Ok(Self::ExternalAuthEmailVerification(
                deserialize_payload(template, payload.as_ref())?,
            )),
            MailTemplate::LoginEmailCode => Ok(Self::LoginEmailCode(deserialize_payload(
                template,
                payload.as_ref(),
            )?)),
            MailTemplate::UserInvitation => Ok(Self::UserInvitation(deserialize_payload(
                template,
                payload.as_ref(),
            )?)),
            MailTemplate::EmailAddressInUse => Ok(Self::EmailAddressInUse(deserialize_payload(
                template,
                payload.as_ref(),
            )?)),
            MailTemplate::SignInMethodAdded => Ok(Self::SignInMethodAdded(deserialize_payload(
                template,
                payload.as_ref(),
            )?)),
        }
    }
}

/// The name a mail greets its recipient by: the profile's display name when it is set and not
/// blank, the account's username otherwise. A flow whose profile row does not exist yet (a
/// registration's mail before the row is written, an invitation) reads none and greets by the
/// username too.
pub(crate) fn recipient_display_name(
    profile: Option<&account_profile::Model>,
    username: &str,
) -> String {
    greeting_name(
        profile.and_then(|profile| profile.display_name.as_deref()),
        username,
    )
}

/// `recipient_display_name` for a display name already read: a stored payload's `display_name`
/// (rows stored before the field existed decode to an empty string) falls back to `username`
/// the same way. The envelope's `To` header takes the same name; lettre renders CR/LF in it as
/// spaces, and the greeting keeps it as escaped body text.
fn greeting_name(display_name: Option<&str>, username: &str) -> String {
    display_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(|| username.to_owned(), str::to_owned)
}

const USERNAME_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "username",
    "settings_template_variable_username_label",
    "settings_template_variable_username_desc",
);
const DISPLAY_NAME_VARIABLE: TemplateVariableSpec = TemplateVariableSpec::new(
    "display_name",
    "settings_template_variable_display_name_label",
    "settings_template_variable_display_name_desc",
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
    DISPLAY_NAME_VARIABLE,
    VERIFICATION_URL_VARIABLE,
    SITE_NAME_VARIABLE,
];
const CONTACT_CHANGE_CONFIRMATION_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    DISPLAY_NAME_VARIABLE,
    VERIFICATION_URL_VARIABLE,
    SITE_NAME_VARIABLE,
];
const PASSWORD_RESET_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    DISPLAY_NAME_VARIABLE,
    RESET_URL_VARIABLE,
    SITE_NAME_VARIABLE,
];
const PASSWORD_RESET_NOTICE_VARIABLES: &[TemplateVariableSpec] =
    &[USERNAME_VARIABLE, DISPLAY_NAME_VARIABLE, SITE_NAME_VARIABLE];
const CONTACT_CHANGE_NOTICE_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    DISPLAY_NAME_VARIABLE,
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
    DISPLAY_NAME_VARIABLE,
    CODE_VARIABLE,
    SITE_NAME_VARIABLE,
    EXPIRES_IN_VARIABLE,
    LANG_VARIABLE,
];
const EMAIL_ADDRESS_IN_USE_VARIABLES: &[TemplateVariableSpec] = &[SITE_NAME_VARIABLE];
const USER_INVITATION_VARIABLES: &[TemplateVariableSpec] = &[
    EMAIL_VARIABLE,
    INVITATION_URL_VARIABLE,
    SITE_NAME_VARIABLE,
    EXPIRES_IN_VARIABLE,
];
const SIGN_IN_METHOD_ADDED_VARIABLES: &[TemplateVariableSpec] = &[
    USERNAME_VARIABLE,
    DISPLAY_NAME_VARIABLE,
    PROVIDER_NAME_VARIABLE,
    EXTERNAL_ACCOUNT_VARIABLE,
    SITE_NAME_VARIABLE,
];

const MAIL_TEMPLATE_DEFINITIONS: &[MailTemplateDefinition] = &[
    MailTemplateDefinition::new(
        MailTemplate::RegisterActivation.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_register_activation",
        REGISTER_ACTIVATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::ContactChangeConfirmation.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_contact_change_confirmation",
        CONTACT_CHANGE_CONFIRMATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::PasswordReset.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_password_reset",
        PASSWORD_RESET_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::PasswordResetNotice.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_password_reset_notice",
        PASSWORD_RESET_NOTICE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::ContactChangeNotice.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_contact_change_notice",
        CONTACT_CHANGE_NOTICE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::ExternalAuthEmailVerification.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_external_auth_email_verification",
        EXTERNAL_AUTH_EMAIL_VERIFICATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::LoginEmailCode.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_login_email_code",
        LOGIN_EMAIL_CODE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::UserInvitation.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_user_invitation",
        USER_INVITATION_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::EmailAddressInUse.code(),
        crate::config::definitions::CONFIG_CATEGORY_MAIL_TEMPLATE,
        "settings_mail_template_group_email_address_in_use",
        EMAIL_ADDRESS_IN_USE_VARIABLES,
    ),
    MailTemplateDefinition::new(
        MailTemplate::SignInMethodAdded.code(),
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
    static CATALOG: OnceLock<std::result::Result<MailTemplateCatalog, MailTemplateCatalogError>> =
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
/// using the runtime-configured template. The account flows' links are stored whole (Forge's
/// URLs, their secret in the fragment). HTML values are escaped; text values are not.
pub fn render(
    runtime_config: &RuntimeConfig,
    template: MailTemplate,
    payload: &StoredMailPayload,
) -> Result<RenderedMail> {
    let placeholders = match MailTemplatePayload::from_stored(template, payload)? {
        MailTemplatePayload::RegisterActivation(payload) => {
            let verification_url = payload.url.clone();
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("verification_url", verification_url.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("verification_url", escape_html(&verification_url)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::ContactChangeConfirmation(payload) => {
            let verification_url = payload.url.clone();
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("verification_url", verification_url.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("verification_url", escape_html(&verification_url)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::PasswordReset(payload) => {
            let reset_url = payload.url.clone();
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("reset_url", reset_url.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("reset_url", escape_html(&reset_url)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::EmailAddressInUse(payload) => placeholder_set(
            vec![("site_name", payload.site_name.clone())],
            vec![("site_name", escape_html(&payload.site_name))],
        ),
        MailTemplatePayload::PasswordResetNotice(payload) => {
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::ContactChangeNotice(payload) => {
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("previous_email", payload.previous_email.clone()),
                    ("new_email", payload.new_email.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("previous_email", escape_html(&payload.previous_email)),
                    ("new_email", escape_html(&payload.new_email)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::ExternalAuthEmailVerification(payload) => {
            let verification_url = payload.verification_url.clone();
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
        MailTemplatePayload::LoginEmailCode(payload) => {
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("code", payload.code.clone()),
                    ("site_name", payload.site_name.clone()),
                    ("expires_in", payload.expires_in.clone()),
                    ("lang", normalize_mail_template_lang(&payload.lang)),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("code", escape_html(&payload.code)),
                    ("site_name", escape_html(&payload.site_name)),
                    ("expires_in", escape_html(&payload.expires_in)),
                    (
                        "lang",
                        escape_html(normalize_mail_template_lang(&payload.lang)),
                    ),
                ],
            )
        }
        MailTemplatePayload::SignInMethodAdded(payload) => {
            let display_name = greeting_name(Some(&payload.display_name), &payload.username);
            placeholder_set(
                vec![
                    ("username", payload.username.clone()),
                    ("display_name", display_name.clone()),
                    ("provider_name", payload.provider_name.clone()),
                    ("external_account", payload.external_account.clone()),
                    ("site_name", payload.site_name.clone()),
                ],
                vec![
                    ("username", escape_html(&payload.username)),
                    ("display_name", escape_html(&display_name)),
                    ("provider_name", escape_html(&payload.provider_name)),
                    ("external_account", escape_html(&payload.external_account)),
                    ("site_name", escape_html(&payload.site_name)),
                ],
            )
        }
        MailTemplatePayload::UserInvitation(payload) => placeholder_set(
            vec![
                ("email", payload.email.clone()),
                ("invitation_url", payload.url.clone()),
                ("site_name", payload.site_name.clone()),
                ("expires_in", payload.expires_in.clone()),
            ],
            vec![
                ("email", escape_html(&payload.email)),
                ("invitation_url", escape_html(&payload.url)),
                ("site_name", escape_html(&payload.site_name)),
                ("expires_in", escape_html(&payload.expires_in)),
            ],
        ),
    };

    let templates = runtime_config.mail_templates();
    Ok(aster_forge_mail::render_template(
        templates.subject(template),
        templates.body(template),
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

/// A lifetime in seconds as a mail names it: whole days, hours or minutes when it is one,
/// otherwise rounded up to minutes ("7 days", "36 hours", "90 minutes").
pub(crate) fn format_mail_duration(total_secs: u64) -> String {
    let total_secs = total_secs.max(1);
    let (value, unit) = if total_secs >= 86_400 && total_secs.is_multiple_of(86_400) {
        (total_secs / 86_400, "day")
    } else if total_secs >= 3_600 && total_secs.is_multiple_of(3_600) {
        (total_secs / 3_600, "hour")
    } else if total_secs >= 60 {
        (total_secs.div_ceil(60), "minute")
    } else {
        (total_secs, "second")
    };
    let suffix = if value == 1 { "" } else { "s" };
    format!("{value} {unit}{suffix}")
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
    template: MailTemplate,
    payload_json: &str,
) -> Result<T> {
    serde_json::from_str(payload_json).map_aster_err_ctx(
        &format!("failed to decode {} mail payload", template.code()),
        AsterError::internal_error,
    )
}

type PlaceholderSet = aster_forge_mail::TemplatePlaceholderSet;

fn placeholder_set(
    text_values: Vec<(&'static str, String)>,
    html_values: Vec<(&'static str, String)>,
) -> PlaceholderSet {
    PlaceholderSet::new(text_values, html_values)
}

#[cfg(test)]
mod tests;
