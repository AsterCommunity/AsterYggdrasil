//! Golden wire fixtures for the audit enums.
//!
//! Every value of both enums, in declaration order, with its stored string
//! and serialized JSON form, asserted byte for byte. The switch from the
//! local `define_audit_wire_enum!` macro to Forge's `str_enum!` (Ygg #193)
//! must leave this file untouched: a changed value, a reordered variant or a
//! value missing a fixture row fails here.

use super::{AuditAction, AuditEntityType};

/// Every audit action with its stored and serialized name, in declaration order.
const ACTION_FIXTURES: &[(&str, AuditAction)] = &[
    ("system_setup", AuditAction::SystemSetup),
    ("server_start", AuditAction::ServerStart),
    ("server_shutdown", AuditAction::ServerShutdown),
    ("config_update", AuditAction::ConfigUpdate),
    ("config_delete", AuditAction::ConfigDelete),
    ("config_action_execute", AuditAction::ConfigActionExecute),
    ("user_register", AuditAction::UserRegister),
    ("user_login", AuditAction::UserLogin),
    ("user_logout", AuditAction::UserLogout),
    ("user_refresh_token", AuditAction::UserRefreshToken),
    ("user_revoke_session", AuditAction::UserRevokeSession),
    (
        "user_revoke_other_sessions",
        AuditAction::UserRevokeOtherSessions,
    ),
    ("user_change_password", AuditAction::UserChangePassword),
    (
        "user_confirm_registration",
        AuditAction::UserConfirmRegistration,
    ),
    (
        "user_request_email_change",
        AuditAction::UserRequestEmailChange,
    ),
    (
        "user_resend_email_change",
        AuditAction::UserResendEmailChange,
    ),
    (
        "user_confirm_email_change",
        AuditAction::UserConfirmEmailChange,
    ),
    (
        "user_request_password_reset",
        AuditAction::UserRequestPasswordReset,
    ),
    (
        "user_confirm_password_reset",
        AuditAction::UserConfirmPasswordReset,
    ),
    ("user_activation_mailed", AuditAction::UserActivationMailed),
    ("user_activation_failed", AuditAction::UserActivationFailed),
    (
        "user_activation_refused",
        AuditAction::UserActivationRefused,
    ),
    (
        "user_address_taken_noticed",
        AuditAction::UserAddressTakenNoticed,
    ),
    (
        "user_password_reset_refused",
        AuditAction::UserPasswordResetRefused,
    ),
    (
        "user_credentials_removed",
        AuditAction::UserCredentialsRemoved,
    ),
    (
        "user_cancel_email_change",
        AuditAction::UserCancelEmailChange,
    ),
    (
        "user_email_change_refused",
        AuditAction::UserEmailChangeRefused,
    ),
    (
        "user_finish_access_review",
        AuditAction::UserFinishAccessReview,
    ),
    ("user_update_profile", AuditAction::UserUpdateProfile),
    ("user_passkey_register", AuditAction::UserPasskeyRegister),
    ("user_passkey_rename", AuditAction::UserPasskeyRename),
    ("user_passkey_delete", AuditAction::UserPasskeyDelete),
    ("user_passkey_login", AuditAction::UserPasskeyLogin),
    (
        "user_passkey_counter_regression",
        AuditAction::UserPasskeyCounterRegression,
    ),
    ("admin_create_user", AuditAction::AdminCreateUser),
    ("admin_update_user", AuditAction::AdminUpdateUser),
    ("admin_disable_user", AuditAction::AdminDisableUser),
    ("admin_delete_user", AuditAction::AdminDeleteUser),
    (
        "admin_create_invitation",
        AuditAction::AdminCreateInvitation,
    ),
    (
        "admin_revoke_invitation",
        AuditAction::AdminRevokeInvitation,
    ),
    (
        "admin_revoke_user_sessions",
        AuditAction::AdminRevokeUserSessions,
    ),
    ("admin_prove_email", AuditAction::AdminProveEmail),
    ("admin_unprove_email", AuditAction::AdminUnproveEmail),
    ("admin_create_user_ban", AuditAction::AdminCreateUserBan),
    ("admin_update_user_ban", AuditAction::AdminUpdateUserBan),
    ("admin_revoke_user_ban", AuditAction::AdminRevokeUserBan),
    ("admin_create_user_group", AuditAction::AdminCreateUserGroup),
    ("admin_update_user_group", AuditAction::AdminUpdateUserGroup),
    ("admin_delete_user_group", AuditAction::AdminDeleteUserGroup),
    ("admin_change_refused", AuditAction::AdminChangeRefused),
    ("admin_delete_config", AuditAction::AdminDeleteConfig),
    ("admin_cleanup_tasks", AuditAction::AdminCleanupTasks),
    ("task_retry", AuditAction::TaskRetry),
    ("task_cancel", AuditAction::TaskCancel),
    (
        "admin_create_external_auth_provider",
        AuditAction::AdminCreateExternalAuthProvider,
    ),
    (
        "admin_update_external_auth_provider",
        AuditAction::AdminUpdateExternalAuthProvider,
    ),
    (
        "admin_delete_external_auth_provider",
        AuditAction::AdminDeleteExternalAuthProvider,
    ),
    (
        "admin_test_external_auth_provider",
        AuditAction::AdminTestExternalAuthProvider,
    ),
    (
        "admin_create_yggdrasil_session_forward_server",
        AuditAction::AdminCreateYggdrasilSessionForwardServer,
    ),
    (
        "admin_update_yggdrasil_session_forward_server",
        AuditAction::AdminUpdateYggdrasilSessionForwardServer,
    ),
    (
        "admin_delete_yggdrasil_session_forward_server",
        AuditAction::AdminDeleteYggdrasilSessionForwardServer,
    ),
    ("mail_send", AuditAction::MailSend),
    ("mail_delivery_failed", AuditAction::MailDeliveryFailed),
    (
        "external_auth_provider_create",
        AuditAction::ExternalAuthProviderCreate,
    ),
    (
        "external_auth_provider_update",
        AuditAction::ExternalAuthProviderUpdate,
    ),
    (
        "external_auth_provider_delete",
        AuditAction::ExternalAuthProviderDelete,
    ),
    (
        "user_external_auth_login",
        AuditAction::UserExternalAuthLogin,
    ),
    ("user_external_auth_link", AuditAction::UserExternalAuthLink),
    (
        "user_external_auth_unlink",
        AuditAction::UserExternalAuthUnlink,
    ),
    (
        "user_external_auth_create",
        AuditAction::UserExternalAuthCreate,
    ),
    (
        "user_external_auth_email_proven",
        AuditAction::UserExternalAuthEmailProven,
    ),
    (
        "minecraft_profile_create",
        AuditAction::MinecraftProfileCreate,
    ),
    (
        "minecraft_profile_rename",
        AuditAction::MinecraftProfileRename,
    ),
    (
        "minecraft_profile_delete",
        AuditAction::MinecraftProfileDelete,
    ),
    (
        "minecraft_texture_upload",
        AuditAction::MinecraftTextureUpload,
    ),
    ("minecraft_texture_bind", AuditAction::MinecraftTextureBind),
    (
        "minecraft_texture_delete",
        AuditAction::MinecraftTextureDelete,
    ),
    (
        "minecraft_texture_library_submit",
        AuditAction::MinecraftTextureLibrarySubmit,
    ),
    (
        "minecraft_texture_library_withdraw",
        AuditAction::MinecraftTextureLibraryWithdraw,
    ),
    (
        "minecraft_texture_library_approve",
        AuditAction::MinecraftTextureLibraryApprove,
    ),
    (
        "minecraft_texture_library_reject",
        AuditAction::MinecraftTextureLibraryReject,
    ),
    (
        "minecraft_texture_library_unpublish",
        AuditAction::MinecraftTextureLibraryUnpublish,
    ),
    (
        "minecraft_texture_report_create",
        AuditAction::MinecraftTextureReportCreate,
    ),
    (
        "minecraft_texture_report_accept",
        AuditAction::MinecraftTextureReportAccept,
    ),
    (
        "minecraft_texture_report_reject",
        AuditAction::MinecraftTextureReportReject,
    ),
    ("yggdrasil_authenticate", AuditAction::YggdrasilAuthenticate),
    (
        "yggdrasil_refresh_token",
        AuditAction::YggdrasilRefreshToken,
    ),
    (
        "yggdrasil_invalidate_token",
        AuditAction::YggdrasilInvalidateToken,
    ),
    ("yggdrasil_signout", AuditAction::YggdrasilSignout),
    ("yggdrasil_join_server", AuditAction::YggdrasilJoinServer),
    (
        "yggdrasil_session_forward_check",
        AuditAction::YggdrasilSessionForwardCheck,
    ),
    ("user_reverify", AuditAction::UserReverify),
    ("user_email_proven", AuditAction::UserEmailProven),
];

/// Every audit entity type with its stored and serialized name, in declaration order.
const ENTITY_TYPE_FIXTURES: &[(&str, AuditEntityType)] = &[
    ("system", AuditEntityType::System),
    ("system_config", AuditEntityType::SystemConfig),
    ("user", AuditEntityType::User),
    ("invitation", AuditEntityType::Invitation),
    ("auth_session", AuditEntityType::AuthSession),
    ("passkey", AuditEntityType::Passkey),
    (
        "external_auth_provider",
        AuditEntityType::ExternalAuthProvider,
    ),
    (
        "external_auth_identity",
        AuditEntityType::ExternalAuthIdentity,
    ),
    ("api_token", AuditEntityType::ApiToken),
    ("mail", AuditEntityType::Mail),
    ("task", AuditEntityType::Task),
    ("user_ban", AuditEntityType::UserBan),
    ("user_group", AuditEntityType::UserGroup),
    ("minecraft_profile", AuditEntityType::MinecraftProfile),
    ("minecraft_texture", AuditEntityType::MinecraftTexture),
    ("yggdrasil_token", AuditEntityType::YggdrasilToken),
    ("yggdrasil_session", AuditEntityType::YggdrasilSession),
];

/// The actions write and read exactly the fixture values, in fixture order.
#[test]
fn audit_action_wire_values_are_byte_for_byte() {
    assert_eq!(
        AuditAction::ALL.len(),
        ACTION_FIXTURES.len(),
        "every action needs exactly one fixture row, in declaration order"
    );
    for (value, &(wire, expected)) in AuditAction::ALL.iter().zip(ACTION_FIXTURES.iter()) {
        assert_eq!(*value, expected, "action declaration order changed");
        assert_eq!(value.as_str(), wire, "stored string changed");
        assert_eq!(value.to_string(), wire, "Display changed");
        assert_eq!(
            serde_json::to_string(value).unwrap(),
            format!("\"{wire}\""),
            "serialized JSON form changed"
        );
        assert_eq!(
            serde_json::from_str::<AuditAction>(&format!("\"{wire}\"")).unwrap(),
            *value,
            "deserialization changed"
        );
    }
}

/// The entity types write and read exactly the fixture values, in fixture order.
#[test]
fn audit_entity_type_wire_values_are_byte_for_byte() {
    assert_eq!(
        AuditEntityType::ALL.len(),
        ENTITY_TYPE_FIXTURES.len(),
        "every entity type needs exactly one fixture row, in declaration order"
    );
    for (value, &(wire, expected)) in AuditEntityType::ALL.iter().zip(ENTITY_TYPE_FIXTURES.iter()) {
        assert_eq!(*value, expected, "entity type declaration order changed");
        assert_eq!(value.as_str(), wire, "stored string changed");
        assert_eq!(value.to_string(), wire, "Display changed");
        assert_eq!(
            serde_json::to_string(value).unwrap(),
            format!("\"{wire}\""),
            "serialized JSON form changed"
        );
        assert_eq!(
            serde_json::from_str::<AuditEntityType>(&format!("\"{wire}\"")).unwrap(),
            *value,
            "deserialization changed"
        );
    }
}

/// An unknown wire string is refused by deserialization on both enums.
#[test]
fn unknown_wire_values_are_refused() {
    assert!(serde_json::from_str::<AuditAction>("\"no_such_action\"").is_err());
    assert!(serde_json::from_str::<AuditEntityType>("\"no_such_entity_type\"").is_err());
}
