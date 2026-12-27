//! Audit trail domain types: actions and audited entity kinds.

#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

aster_forge_macros::str_enum! {
    /// One auditable operation, persisted with its stable snake_case name.
    ///
    /// The name doubles as the database value and the wire value served to
    /// the admin audit view; never rename an existing entry.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
    pub enum AuditAction {
        /// Audit action stored and serialized as `system_setup`.
        SystemSetup => "system_setup",
        /// Audit action stored and serialized as `server_start`.
        ServerStart => "server_start",
        /// Audit action stored and serialized as `server_shutdown`.
        ServerShutdown => "server_shutdown",
        /// Audit action stored and serialized as `config_update`.
        ConfigUpdate => "config_update",
        /// Audit action stored and serialized as `config_delete`.
        ConfigDelete => "config_delete",
        /// Audit action stored and serialized as `config_action_execute`.
        ConfigActionExecute => "config_action_execute",
        /// Audit action stored and serialized as `user_register`.
        UserRegister => "user_register",
        /// Audit action stored and serialized as `user_login`.
        UserLogin => "user_login",
        /// Audit action stored and serialized as `user_logout`.
        UserLogout => "user_logout",
        /// Audit action stored and serialized as `user_refresh_token`.
        UserRefreshToken => "user_refresh_token",
        /// Audit action stored and serialized as `user_revoke_session`.
        UserRevokeSession => "user_revoke_session",
        /// Audit action stored and serialized as `user_revoke_other_sessions`.
        UserRevokeOtherSessions => "user_revoke_other_sessions",
        /// Audit action stored and serialized as `user_change_password`.
        UserChangePassword => "user_change_password",
        /// Audit action stored and serialized as `user_confirm_registration`.
        UserConfirmRegistration => "user_confirm_registration",
        /// Audit action stored and serialized as `user_request_email_change`.
        UserRequestEmailChange => "user_request_email_change",
        /// Audit action stored and serialized as `user_resend_email_change`.
        UserResendEmailChange => "user_resend_email_change",
        /// Audit action stored and serialized as `user_confirm_email_change`.
        UserConfirmEmailChange => "user_confirm_email_change",
        /// Audit action stored and serialized as `user_request_password_reset`.
        UserRequestPasswordReset => "user_request_password_reset",
        /// Audit action stored and serialized as `user_confirm_password_reset`.
        UserConfirmPasswordReset => "user_confirm_password_reset",
        /// Audit action stored and serialized as `user_activation_mailed`.
        UserActivationMailed => "user_activation_mailed",
        /// Audit action stored and serialized as `user_activation_failed`.
        UserActivationFailed => "user_activation_failed",
        /// Audit action stored and serialized as `user_activation_refused`.
        UserActivationRefused => "user_activation_refused",
        /// Audit action stored and serialized as `user_address_taken_noticed`.
        UserAddressTakenNoticed => "user_address_taken_noticed",
        /// Audit action stored and serialized as `user_password_reset_refused`.
        UserPasswordResetRefused => "user_password_reset_refused",
        /// Audit action stored and serialized as `user_credentials_removed`.
        UserCredentialsRemoved => "user_credentials_removed",
        /// Audit action stored and serialized as `user_cancel_email_change`.
        UserCancelEmailChange => "user_cancel_email_change",
        /// Audit action stored and serialized as `user_email_change_refused`.
        UserEmailChangeRefused => "user_email_change_refused",
        /// Audit action stored and serialized as `user_finish_access_review`.
        UserFinishAccessReview => "user_finish_access_review",
        /// Audit action stored and serialized as `user_update_profile`.
        UserUpdateProfile => "user_update_profile",
        /// Audit action stored and serialized as `user_passkey_register`.
        UserPasskeyRegister => "user_passkey_register",
        /// Audit action stored and serialized as `user_passkey_rename`.
        UserPasskeyRename => "user_passkey_rename",
        /// Audit action stored and serialized as `user_passkey_delete`.
        UserPasskeyDelete => "user_passkey_delete",
        /// Audit action stored and serialized as `user_passkey_login`.
        UserPasskeyLogin => "user_passkey_login",
        /// Audit action stored and serialized as `user_passkey_counter_regression`.
        UserPasskeyCounterRegression => "user_passkey_counter_regression",
        /// Audit action stored and serialized as `admin_create_user`.
        AdminCreateUser => "admin_create_user",
        /// Audit action stored and serialized as `admin_update_user`.
        AdminUpdateUser => "admin_update_user",
        /// Audit action stored and serialized as `admin_disable_user`.
        AdminDisableUser => "admin_disable_user",
        /// Audit action stored and serialized as `admin_delete_user`.
        AdminDeleteUser => "admin_delete_user",
        /// Audit action stored and serialized as `admin_create_invitation`.
        AdminCreateInvitation => "admin_create_invitation",
        /// Audit action stored and serialized as `admin_revoke_invitation`.
        AdminRevokeInvitation => "admin_revoke_invitation",
        /// Audit action stored and serialized as `admin_revoke_user_sessions`.
        AdminRevokeUserSessions => "admin_revoke_user_sessions",
        /// Audit action stored and serialized as `admin_prove_email`.
        AdminProveEmail => "admin_prove_email",
        /// Audit action stored and serialized as `admin_unprove_email`.
        AdminUnproveEmail => "admin_unprove_email",
        /// Audit action stored and serialized as `admin_create_user_ban`.
        AdminCreateUserBan => "admin_create_user_ban",
        /// Audit action stored and serialized as `admin_update_user_ban`.
        AdminUpdateUserBan => "admin_update_user_ban",
        /// Audit action stored and serialized as `admin_revoke_user_ban`.
        AdminRevokeUserBan => "admin_revoke_user_ban",
        /// Audit action stored and serialized as `admin_create_user_group`.
        AdminCreateUserGroup => "admin_create_user_group",
        /// Audit action stored and serialized as `admin_update_user_group`.
        AdminUpdateUserGroup => "admin_update_user_group",
        /// Audit action stored and serialized as `admin_delete_user_group`.
        AdminDeleteUserGroup => "admin_delete_user_group",
        /// Audit action stored and serialized as `admin_change_refused`.
        AdminChangeRefused => "admin_change_refused",
        /// Audit action stored and serialized as `admin_delete_config`.
        AdminDeleteConfig => "admin_delete_config",
        /// Audit action stored and serialized as `admin_cleanup_tasks`.
        AdminCleanupTasks => "admin_cleanup_tasks",
        /// Audit action stored and serialized as `task_retry`.
        TaskRetry => "task_retry",
        /// Audit action stored and serialized as `task_cancel`.
        TaskCancel => "task_cancel",
        /// Audit action stored and serialized as `admin_create_external_auth_provider`.
        AdminCreateExternalAuthProvider => "admin_create_external_auth_provider",
        /// Audit action stored and serialized as `admin_update_external_auth_provider`.
        AdminUpdateExternalAuthProvider => "admin_update_external_auth_provider",
        /// Audit action stored and serialized as `admin_delete_external_auth_provider`.
        AdminDeleteExternalAuthProvider => "admin_delete_external_auth_provider",
        /// Audit action stored and serialized as `admin_test_external_auth_provider`.
        AdminTestExternalAuthProvider => "admin_test_external_auth_provider",
        /// Audit action stored and serialized as `admin_create_yggdrasil_session_forward_server`.
        AdminCreateYggdrasilSessionForwardServer => "admin_create_yggdrasil_session_forward_server",
        /// Audit action stored and serialized as `admin_update_yggdrasil_session_forward_server`.
        AdminUpdateYggdrasilSessionForwardServer => "admin_update_yggdrasil_session_forward_server",
        /// Audit action stored and serialized as `admin_delete_yggdrasil_session_forward_server`.
        AdminDeleteYggdrasilSessionForwardServer => "admin_delete_yggdrasil_session_forward_server",
        /// Audit action stored and serialized as `mail_send`.
        MailSend => "mail_send",
        /// Audit action stored and serialized as `mail_delivery_failed`.
        MailDeliveryFailed => "mail_delivery_failed",
        /// Audit action stored and serialized as `external_auth_provider_create`.
        ExternalAuthProviderCreate => "external_auth_provider_create",
        /// Audit action stored and serialized as `external_auth_provider_update`.
        ExternalAuthProviderUpdate => "external_auth_provider_update",
        /// Audit action stored and serialized as `external_auth_provider_delete`.
        ExternalAuthProviderDelete => "external_auth_provider_delete",
        /// Audit action stored and serialized as `user_external_auth_login`.
        UserExternalAuthLogin => "user_external_auth_login",
        /// Audit action stored and serialized as `user_external_auth_link`.
        UserExternalAuthLink => "user_external_auth_link",
        /// Audit action stored and serialized as `user_external_auth_unlink`.
        UserExternalAuthUnlink => "user_external_auth_unlink",
        /// Audit action stored and serialized as `user_external_auth_create`.
        UserExternalAuthCreate => "user_external_auth_create",
        /// Audit action stored and serialized as `user_external_auth_email_proven`.
        UserExternalAuthEmailProven => "user_external_auth_email_proven",
        /// Audit action stored and serialized as `minecraft_profile_create`.
        MinecraftProfileCreate => "minecraft_profile_create",
        /// Audit action stored and serialized as `minecraft_profile_rename`.
        MinecraftProfileRename => "minecraft_profile_rename",
        /// Audit action stored and serialized as `minecraft_profile_delete`.
        MinecraftProfileDelete => "minecraft_profile_delete",
        /// Audit action stored and serialized as `minecraft_texture_upload`.
        MinecraftTextureUpload => "minecraft_texture_upload",
        /// Audit action stored and serialized as `minecraft_texture_bind`.
        MinecraftTextureBind => "minecraft_texture_bind",
        /// Audit action stored and serialized as `minecraft_texture_delete`.
        MinecraftTextureDelete => "minecraft_texture_delete",
        /// Audit action stored and serialized as `minecraft_texture_library_submit`.
        MinecraftTextureLibrarySubmit => "minecraft_texture_library_submit",
        /// Audit action stored and serialized as `minecraft_texture_library_withdraw`.
        MinecraftTextureLibraryWithdraw => "minecraft_texture_library_withdraw",
        /// Audit action stored and serialized as `minecraft_texture_library_approve`.
        MinecraftTextureLibraryApprove => "minecraft_texture_library_approve",
        /// Audit action stored and serialized as `minecraft_texture_library_reject`.
        MinecraftTextureLibraryReject => "minecraft_texture_library_reject",
        /// Audit action stored and serialized as `minecraft_texture_library_unpublish`.
        MinecraftTextureLibraryUnpublish => "minecraft_texture_library_unpublish",
        /// Audit action stored and serialized as `minecraft_texture_report_create`.
        MinecraftTextureReportCreate => "minecraft_texture_report_create",
        /// Audit action stored and serialized as `minecraft_texture_report_accept`.
        MinecraftTextureReportAccept => "minecraft_texture_report_accept",
        /// Audit action stored and serialized as `minecraft_texture_report_reject`.
        MinecraftTextureReportReject => "minecraft_texture_report_reject",
        /// Audit action stored and serialized as `yggdrasil_authenticate`.
        YggdrasilAuthenticate => "yggdrasil_authenticate",
        /// Audit action stored and serialized as `yggdrasil_refresh_token`.
        YggdrasilRefreshToken => "yggdrasil_refresh_token",
        /// Audit action stored and serialized as `yggdrasil_invalidate_token`.
        YggdrasilInvalidateToken => "yggdrasil_invalidate_token",
        /// Audit action stored and serialized as `yggdrasil_signout`.
        YggdrasilSignout => "yggdrasil_signout",
        /// Audit action stored and serialized as `yggdrasil_join_server`.
        YggdrasilJoinServer => "yggdrasil_join_server",
        /// Audit action stored and serialized as `yggdrasil_session_forward_check`.
        YggdrasilSessionForwardCheck => "yggdrasil_session_forward_check",
        /// Audit action stored and serialized as `user_reverify`.
        UserReverify => "user_reverify",
        /// Audit action stored and serialized as `user_email_proven`.
        UserEmailProven => "user_email_proven",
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
            | Self::UserPasskeyCounterRegression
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
            | Self::AdminProveEmail
            | Self::AdminUnproveEmail
            | Self::AdminCreateUserBan
            | Self::AdminUpdateUserBan
            | Self::AdminRevokeUserBan
            | Self::AdminCreateUserGroup
            | Self::AdminUpdateUserGroup
            | Self::AdminDeleteUserGroup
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

aster_forge_macros::str_enum! {
    /// Kind of the entity an audit entry points at, paired with the entry's
    /// entity id.
    ///
    /// The name doubles as the database value and the wire value served to
    /// the admin audit view; never rename an existing entry.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
    pub enum AuditEntityType {
        /// Audit entity type stored and serialized as `system`.
        System => "system",
        /// Audit entity type stored and serialized as `system_config`.
        SystemConfig => "system_config",
        /// Audit entity type stored and serialized as `user`.
        User => "user",
        /// Audit entity type stored and serialized as `invitation`.
        Invitation => "invitation",
        /// Audit entity type stored and serialized as `auth_session`.
        AuthSession => "auth_session",
        /// Audit entity type stored and serialized as `passkey`.
        Passkey => "passkey",
        /// Audit entity type stored and serialized as `external_auth_provider`.
        ExternalAuthProvider => "external_auth_provider",
        /// Audit entity type stored and serialized as `external_auth_identity`.
        ExternalAuthIdentity => "external_auth_identity",
        /// Audit entity type stored and serialized as `api_token`.
        ApiToken => "api_token",
        /// Audit entity type stored and serialized as `mail`.
        Mail => "mail",
        /// Audit entity type stored and serialized as `task`.
        Task => "task",
        /// Audit entity type stored and serialized as `user_ban`.
        UserBan => "user_ban",
        /// Audit entity type stored and serialized as `user_group`.
        UserGroup => "user_group",
        /// Audit entity type stored and serialized as `minecraft_profile`.
        MinecraftProfile => "minecraft_profile",
        /// Audit entity type stored and serialized as `minecraft_texture`.
        MinecraftTexture => "minecraft_texture",
        /// Audit entity type stored and serialized as `yggdrasil_token`.
        YggdrasilToken => "yggdrasil_token",
        /// Audit entity type stored and serialized as `yggdrasil_session`.
        YggdrasilSession => "yggdrasil_session",
    }
}

#[cfg(test)]
mod tests;
