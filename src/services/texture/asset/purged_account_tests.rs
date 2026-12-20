//! A request that outlives its account: an administrator deletes the account and its purge runs
//! while the request is under way, so the request's transaction finds no profile row to lock. It
//! answers as an ended session does, not with a server error or a foreign-key failure.

use aster_forge_api::NullablePatch;
use aster_forge_auth::sessions::Actor;
use aster_yggdrasil_model::types::user::UserRole;
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureModel, MinecraftTextureType, MinecraftTextureVisibility,
};

use super::lifecycle_tests::publish_public_texture;
use super::tests::{png, test_state};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::account_profile_repo;
use crate::runtime::{AppState, test_support};
use crate::services::ops::audit::AuditRequestInfo;
use crate::services::texture::*;

/// A state with its texture root.
async fn state() -> (AppState, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("ygg-purged-account-{}", uuid::Uuid::new_v4()));
    let state = test_state(root.to_string_lossy().into_owned()).await;
    (state, root)
}

/// An account deleted by an administrator and purged by its task: Forge keeps the account row,
/// the purge removed its profile row.
async fn purged_account(state: &AppState) -> i64 {
    let id = test_support::create_account(
        state,
        "purged-user",
        "purged-user@example.test",
        UserRole::User,
    )
    .await
    .id();
    crate::services::user::admin::delete_user(
        state,
        Actor::Offline,
        id,
        &AuditRequestInfo {
            ip_address: None,
            user_agent: None,
        },
    )
    .await
    .expect("the account is deleted");
    crate::services::ops::task::test_support::run_due(state).await;
    assert!(
        account_profile_repo::find_by_id(state.writer_db(), id)
            .await
            .expect("the profile row should read")
            .is_none(),
        "the purge removed the profile row"
    );
    id
}

/// Copying a library texture into a purged account's wardrobe answers `auth.token_invalid`, as
/// the session check answers an account without its profile row.
#[tokio::test]
async fn a_library_copy_for_a_purged_account_answers_as_an_ended_session() {
    let (state, root) = state().await;
    let owner = test_support::create_account(
        &state,
        "library-owner",
        "library-owner@example.test",
        UserRole::User,
    )
    .await
    .id();
    let (published, _) = publish_public_texture(&state, owner, &root).await;
    let purged = purged_account(&state).await;

    let error = copy_public_texture_to_wardrobe(
        &state,
        purged,
        published.texture.id,
        NullablePatch::Absent,
    )
    .await
    .expect_err("a purged account has no wardrobe to copy into");
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthTokenInvalid);
    tokio::fs::remove_dir_all(root).await.unwrap();
}

/// An upload for a purged account answers `InvalidToken`, as the upload's token check answers a
/// token that is no longer live.
#[tokio::test]
async fn an_upload_for_a_purged_account_answers_as_an_ended_session() {
    let (state, root) = state().await;
    let purged = purged_account(&state).await;
    tokio::fs::create_dir_all(&root).await.unwrap();
    let source = root.join(format!("{}.source.png", uuid::Uuid::new_v4()));
    tokio::fs::write(&source, png(64, 64)).await.unwrap();

    let error = store_wardrobe_texture(
        &state,
        purged,
        MinecraftTextureType::Skin,
        MinecraftTextureModel::Default,
        MinecraftTextureVisibility::Private,
        None,
        source,
    )
    .await
    .expect_err("a purged account has no wardrobe to store into");
    assert_eq!(error.kind(), TextureErrorKind::InvalidToken);
    tokio::fs::remove_dir_all(root).await.unwrap();
}
