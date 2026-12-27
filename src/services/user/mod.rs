//! 用户资料、封禁、邀请注册和管理员用户管理服务。

pub mod account;
pub mod account_hooks;
pub mod admin;
mod admin_actor;
pub use admin_actor::ResourceWriter;
pub(super) use admin_actor::role_in;
mod admin_guard;
pub mod ban;
pub mod group;
pub mod invitation;
pub mod profile;
