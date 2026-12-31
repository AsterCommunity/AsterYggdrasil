//! Yggdrasil 协议域：协议流程、会话转发上游基础设施和签名密钥管理。

pub mod session_flow;
pub mod session_forward;
pub mod signature;

pub(crate) use session_flow::ensure_profile_name_policy_compatible;
pub use session_flow::{
    DeleteMinecraftProfileResult, LauncherSession, LauncherSignIn, MinecraftProfileInfo,
    RenameMinecraftProfileResult, YggdrasilError, YggdrasilErrorKind, authenticate, create_profile,
    delete_profile_as_admin, delete_profile_for_user, forwarded_texture_url, has_joined,
    invalidate, join, launcher_session_for_protocol, metadata,
    minecraft_services_player_attributes, minecraft_services_privacy_blocklist,
    minecraft_services_privileges, profile_by_uuid, profile_info, profile_key_certificate,
    profile_summary, profiles_by_names, refresh, rename_profile, rename_profile_for_user, signout,
    validate,
};
