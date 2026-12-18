//! Audit trail domain types: actions and audited entity kinds.

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use std::fmt;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

/// Defines one audit wire enum whose variant names double as stable
/// snake_case database values. The literal listed per variant is the single
/// source of truth for SeaORM storage, serde serialization, and the
/// `as_str`/`from_str_name` pair.
macro_rules! define_audit_wire_enum {
    (
        $(#[$enum_meta:meta])*
        $enum_name:ident, $kind:literal {
            $($variant:ident => $wire_value:literal),+ $(,)?
        }
    ) => {
        $(#[$enum_meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, DeriveActiveEnum, Serialize, Deserialize)]
        #[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
        #[sea_orm(rs_type = "String", db_type = "String(StringLen::N(64))")]
        #[serde(rename_all = "snake_case")]
        pub enum $enum_name {
            $(
                #[doc = concat!("Audit ", $kind, " stored and serialized as `", $wire_value, "`.")]
                #[sea_orm(string_value = $wire_value)]
                #[serde(rename = $wire_value)]
                $variant,
            )+
        }

        impl $enum_name {
            /// Number of distinct audit values; grows with the enum.
            pub const COUNT: usize = <[()]>::len(&[$(define_audit_wire_enum!(@unit $variant)),+]);
            /// Every value in declaration order, the canonical iteration order.
            pub const ALL: [Self; Self::COUNT] = [$(Self::$variant,)+];

            /// Stable snake_case storage and serialization name.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire_value,)+
                }
            }

            /// Parses back a name produced by [`$enum_name::as_str`].
            pub fn from_str_name(value: &str) -> Option<Self> {
                match value {
                    $($wire_value => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Zero-based position in [`$enum_name::ALL`], used as a dense
            /// index for per-value aggregation.
            pub fn index(self) -> usize {
                Self::ALL
                    .iter()
                    .position(|value| *value == self)
                    .expect(concat!(
                        "audit ",
                        $kind,
                        " should be present in ",
                        stringify!($enum_name),
                        "::ALL"
                    ))
            }
        }
    };
    (@unit $variant:ident) => { () };
}

define_audit_wire_enum! {
    /// One auditable operation, persisted with its stable snake_case name.
    ///
    /// The name doubles as the database value and the wire value served to
    /// the admin audit view; never rename an existing entry.
    AuditAction, "action" {
    SystemSetup => "system_setup",
    ServerStart => "server_start",
    ServerShutdown => "server_shutdown",
    ConfigUpdate => "config_update",
    ConfigDelete => "config_delete",
    ConfigActionExecute => "config_action_execute",
    UserRegister => "user_register",
    UserLogin => "user_login",
    UserLogout => "user_logout",
    UserRefreshToken => "user_refresh_token",
    UserRevokeSession => "user_revoke_session",
    UserRevokeOtherSessions => "user_revoke_other_sessions",
    UserChangePassword => "user_change_password",
    UserConfirmRegistration => "user_confirm_registration",
    UserRequestEmailChange => "user_request_email_change",
    UserResendEmailChange => "user_resend_email_change",
    UserConfirmEmailChange => "user_confirm_email_change",
    UserRequestPasswordReset => "user_request_password_reset",
    UserConfirmPasswordReset => "user_confirm_password_reset",
    UserActivationMailed => "user_activation_mailed",
    UserActivationFailed => "user_activation_failed",
    UserActivationRefused => "user_activation_refused",
    UserAddressTakenNoticed => "user_address_taken_noticed",
    UserPasswordResetRefused => "user_password_reset_refused",
    UserCredentialsRemoved => "user_credentials_removed",
    UserCancelEmailChange => "user_cancel_email_change",
    UserEmailChangeRefused => "user_email_change_refused",
    UserFinishAccessReview => "user_finish_access_review",
    UserUpdateProfile => "user_update_profile",
    UserPasskeyRegister => "user_passkey_register",
    UserPasskeyRename => "user_passkey_rename",
    UserPasskeyDelete => "user_passkey_delete",
    UserPasskeyLogin => "user_passkey_login",
    AdminCreateUser => "admin_create_user",
    AdminUpdateUser => "admin_update_user",
    AdminDisableUser => "admin_disable_user",
    AdminDeleteUser => "admin_delete_user",
    AdminCreateInvitation => "admin_create_invitation",
    AdminRevokeInvitation => "admin_revoke_invitation",
    AdminRevokeUserSessions => "admin_revoke_user_sessions",
    AdminCreateUserBan => "admin_create_user_ban",
    AdminUpdateUserBan => "admin_update_user_ban",
    AdminRevokeUserBan => "admin_revoke_user_ban",
    AdminChangeRefused => "admin_change_refused",
    AdminDeleteConfig => "admin_delete_config",
    AdminCleanupTasks => "admin_cleanup_tasks",
    TaskRetry => "task_retry",
    TaskCancel => "task_cancel",
    AdminCreateExternalAuthProvider => "admin_create_external_auth_provider",
    AdminUpdateExternalAuthProvider => "admin_update_external_auth_provider",
    AdminDeleteExternalAuthProvider => "admin_delete_external_auth_provider",
    AdminTestExternalAuthProvider => "admin_test_external_auth_provider",
    AdminCreateYggdrasilSessionForwardServer => "admin_create_yggdrasil_session_forward_server",
    AdminUpdateYggdrasilSessionForwardServer => "admin_update_yggdrasil_session_forward_server",
    AdminDeleteYggdrasilSessionForwardServer => "admin_delete_yggdrasil_session_forward_server",
    MailSend => "mail_send",
    MailDeliveryFailed => "mail_delivery_failed",
    ExternalAuthProviderCreate => "external_auth_provider_create",
    ExternalAuthProviderUpdate => "external_auth_provider_update",
    ExternalAuthProviderDelete => "external_auth_provider_delete",
    UserExternalAuthLogin => "user_external_auth_login",
    UserExternalAuthLink => "user_external_auth_link",
    UserExternalAuthUnlink => "user_external_auth_unlink",
    UserExternalAuthCreate => "user_external_auth_create",
    UserExternalAuthEmailProven => "user_external_auth_email_proven",
    MinecraftProfileCreate => "minecraft_profile_create",
    MinecraftProfileRename => "minecraft_profile_rename",
    MinecraftProfileDelete => "minecraft_profile_delete",
    MinecraftTextureUpload => "minecraft_texture_upload",
    MinecraftTextureBind => "minecraft_texture_bind",
    MinecraftTextureDelete => "minecraft_texture_delete",
    MinecraftTextureLibrarySubmit => "minecraft_texture_library_submit",
    MinecraftTextureLibraryWithdraw => "minecraft_texture_library_withdraw",
    MinecraftTextureLibraryApprove => "minecraft_texture_library_approve",
    MinecraftTextureLibraryReject => "minecraft_texture_library_reject",
    MinecraftTextureLibraryUnpublish => "minecraft_texture_library_unpublish",
    MinecraftTextureReportCreate => "minecraft_texture_report_create",
    MinecraftTextureReportAccept => "minecraft_texture_report_accept",
    MinecraftTextureReportReject => "minecraft_texture_report_reject",
    YggdrasilAuthenticate => "yggdrasil_authenticate",
    YggdrasilRefreshToken => "yggdrasil_refresh_token",
    YggdrasilInvalidateToken => "yggdrasil_invalidate_token",
    YggdrasilSignout => "yggdrasil_signout",
    YggdrasilJoinServer => "yggdrasil_join_server",
    YggdrasilSessionForwardCheck => "yggdrasil_session_forward_check",
    UserReverify => "user_reverify",
    UserEmailProven => "user_email_proven",
    }
}

impl AsRef<str> for AuditAction {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl AuditAction {
    /// Coarse category shown in the admin audit view (`system`, `config`,
    /// `task`, `user`, `yggdrasil`, `admin`, `mail`, `external_auth`).
    pub const fn group(self) -> &'static str {
        match self {
            Self::SystemSetup | Self::ServerStart | Self::ServerShutdown => "system",
            Self::ConfigUpdate
            | Self::ConfigDelete
            | Self::ConfigActionExecute
            | Self::AdminDeleteConfig
            | Self::AdminCreateYggdrasilSessionForwardServer
            | Self::AdminUpdateYggdrasilSessionForwardServer
            | Self::AdminDeleteYggdrasilSessionForwardServer => "config",
            Self::AdminCleanupTasks | Self::TaskRetry | Self::TaskCancel => "task",
            Self::UserRegister
            | Self::UserLogin
            | Self::UserLogout
            | Self::UserRefreshToken
            | Self::UserRevokeSession
            | Self::UserRevokeOtherSessions
            | Self::UserChangePassword
            | Self::UserConfirmRegistration
            | Self::UserRequestEmailChange
            | Self::UserResendEmailChange
            | Self::UserConfirmEmailChange
            | Self::UserRequestPasswordReset
            | Self::UserConfirmPasswordReset
            | Self::UserActivationMailed
            | Self::UserActivationFailed
            | Self::UserActivationRefused
            | Self::UserAddressTakenNoticed
            | Self::UserPasswordResetRefused
            | Self::UserCredentialsRemoved
            | Self::UserCancelEmailChange
            | Self::UserEmailChangeRefused
            | Self::UserFinishAccessReview
            | Self::UserUpdateProfile
            | Self::UserPasskeyRegister
            | Self::UserPasskeyRename
            | Self::UserPasskeyDelete
            | Self::UserPasskeyLogin
            | Self::UserReverify
            | Self::UserEmailProven
            | Self::MinecraftProfileCreate
            | Self::MinecraftProfileRename
            | Self::MinecraftProfileDelete
            | Self::MinecraftTextureUpload
            | Self::MinecraftTextureBind
            | Self::MinecraftTextureDelete
            | Self::MinecraftTextureLibrarySubmit
            | Self::MinecraftTextureLibraryWithdraw
            | Self::MinecraftTextureReportCreate => "user",
            Self::YggdrasilAuthenticate
            | Self::YggdrasilRefreshToken
            | Self::YggdrasilInvalidateToken
            | Self::YggdrasilSignout
            | Self::YggdrasilJoinServer
            | Self::YggdrasilSessionForwardCheck => "yggdrasil",
            Self::AdminCreateUser
            | Self::AdminUpdateUser
            | Self::AdminDisableUser
            | Self::AdminDeleteUser
            | Self::AdminCreateInvitation
            | Self::AdminRevokeInvitation
            | Self::AdminRevokeUserSessions
            | Self::AdminCreateUserBan
            | Self::AdminUpdateUserBan
            | Self::AdminRevokeUserBan
            | Self::AdminChangeRefused => "admin",
            Self::MinecraftTextureLibraryApprove
            | Self::MinecraftTextureLibraryReject
            | Self::MinecraftTextureLibraryUnpublish
            | Self::MinecraftTextureReportAccept
            | Self::MinecraftTextureReportReject => "admin",
            Self::MailSend | Self::MailDeliveryFailed => "mail",
            Self::AdminCreateExternalAuthProvider
            | Self::AdminUpdateExternalAuthProvider
            | Self::AdminDeleteExternalAuthProvider
            | Self::AdminTestExternalAuthProvider
            | Self::ExternalAuthProviderCreate
            | Self::ExternalAuthProviderUpdate
            | Self::ExternalAuthProviderDelete
            | Self::UserExternalAuthLogin
            | Self::UserExternalAuthLink
            | Self::UserExternalAuthUnlink
            | Self::UserExternalAuthCreate
            | Self::UserExternalAuthEmailProven => "external_auth",
        }
    }
}

impl fmt::Display for AuditAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

define_audit_wire_enum! {
    /// Kind of the entity an audit entry points at, paired with the entry's
    /// entity id.
    ///
    /// The name doubles as the database value and the wire value served to
    /// the admin audit view; never rename an existing entry.
    AuditEntityType, "entity type" {
        System => "system",
        SystemConfig => "system_config",
        User => "user",
        Invitation => "invitation",
        AuthSession => "auth_session",
        Passkey => "passkey",
        ExternalAuthProvider => "external_auth_provider",
        ExternalAuthIdentity => "external_auth_identity",
        ApiToken => "api_token",
        Mail => "mail",
        Task => "task",
        UserBan => "user_ban",
        MinecraftProfile => "minecraft_profile",
        MinecraftTexture => "minecraft_texture",
        YggdrasilToken => "yggdrasil_token",
        YggdrasilSession => "yggdrasil_session",
    }
}

impl AsRef<str> for AuditEntityType {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for AuditEntityType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests;
