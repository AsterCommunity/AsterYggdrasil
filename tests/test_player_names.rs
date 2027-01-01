//! Player names are unique ignoring letter case (#174): Forge's name key holds the unique index,
//! and every lookup by name ignores ASCII letter case. The migration that fills the keys and the
//! upgrade's refusals are tested in `aster_yggdrasil_migration` (`account_adoption_tests`).
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use aster_forge_api::PageLimit;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::config::yggdrasil::YGGDRASIL_PROFILE_NAME_POLICY;
use aster_yggdrasil::db::repository::minecraft_profile_repo;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::user::ResourceWriter;
use aster_yggdrasil::services::yggdrasil;
use aster_yggdrasil_model::types::user::UserRole;
use sea_orm::{ActiveModelTrait, Set};

async fn owner(state: &AppState, username: &str) -> i64 {
    common::accounts::create_account(
        state,
        username,
        &format!("{username}@example.com"),
        UserRole::User,
    )
    .await
    .id()
}

/// A second profile whose name differs only in letter case is refused, for another account and
/// for the same one, at creation and at a rename.
#[actix_web::test]
async fn a_name_that_differs_only_in_case_is_taken() {
    let state = common::setup().await;
    let steve = owner(&state, "steve-owner").await;
    let alex = owner(&state, "alex-owner").await;
    yggdrasil::create_profile(&state, steve, "Steve")
        .await
        .unwrap();

    for (owner, name) in [(alex, "steve"), (alex, "STEVE"), (steve, "sTeVe")] {
        let error = yggdrasil::create_profile(&state, owner, name)
            .await
            .unwrap_err();
        assert_eq!(
            error.api_error_code(),
            AsterErrorCode::MinecraftProfileNameTaken,
            "{name}"
        );
    }

    let other = yggdrasil::create_profile(&state, alex, "Alex")
        .await
        .unwrap();
    let error = yggdrasil::rename_profile(&state, ResourceWriter::Owner, other, "STEVE")
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::MinecraftProfileNameTaken
    );
}

/// A player may change only the letter case of their own name; the new spelling is kept.
#[actix_web::test]
async fn changing_only_the_case_of_ones_own_name_is_allowed() {
    let state = common::setup().await;
    let owner = owner(&state, "case-owner").await;
    let profile = yggdrasil::create_profile(&state, owner, "Notch")
        .await
        .unwrap();

    let renamed = yggdrasil::rename_profile(&state, ResourceWriter::Owner, profile, "NOTCH")
        .await
        .unwrap();

    assert_eq!(renamed.profile.name, "NOTCH");
    assert_eq!(renamed.old_name, "Notch");
    let policy = state.runtime_config().yggdrasil();
    let found = minecraft_profile_repo::find_by_name(
        state.writer_db(),
        "notch",
        &policy.profile_name_policy,
    )
    .await
    .unwrap()
    .expect("the renamed profile is found in any case");
    assert_eq!(found.name, "NOTCH");
    assert_eq!(found.name_key, minecraft_profile_repo::name_key("Notch"));
}

/// Lookups by name ignore ASCII letter case and return the stored spelling. A spelling outside
/// ASCII that Unicode folds to the same name (`ſ`, long s) finds nothing: player names compare
/// as in Minecraft.
#[actix_web::test]
async fn lookups_ignore_ascii_case_only() {
    let state = common::setup().await;
    let owner = owner(&state, "lookup-owner").await;
    let steve = yggdrasil::create_profile(&state, owner, "Steve")
        .await
        .unwrap();
    let alex = yggdrasil::create_profile(&state, owner, "alex_2")
        .await
        .unwrap();

    let policy = &state.runtime_config().yggdrasil().profile_name_policy;
    for name in ["Steve", "steve", "STEVE"] {
        let found = minecraft_profile_repo::find_by_name(state.writer_db(), name, policy)
            .await
            .unwrap()
            .expect("found ignoring case");
        assert_eq!(
            (found.id, found.name.as_str()),
            (steve.id, "Steve"),
            "{name}"
        );
    }
    assert!(
        minecraft_profile_repo::find_by_name(state.writer_db(), "\u{17F}teve", policy)
            .await
            .unwrap()
            .is_none()
    );

    let names = ["STEVE", "Alex_2", "\u{17F}teve", "nobody"].map(str::to_owned);
    let ids: Vec<i64> = minecraft_profile_repo::list_by_names(state.writer_db(), &names, policy)
        .await
        .unwrap()
        .iter()
        .map(|profile| profile.id)
        .collect();
    assert_eq!(ids, [steve.id, alex.id]);

    let summaries = yggdrasil::profiles_by_names(&state, &["sTEVE".to_owned()])
        .await
        .unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].name, "Steve");
}

/// The admin name filter ignores ASCII letter case like the other lookups, and a spelling that
/// is no player's name (`ſ`, long s) lists nothing.
#[actix_web::test]
async fn the_admin_name_filter_ignores_ascii_case_only() {
    let state = common::setup().await;
    let owner = owner(&state, "filter-owner").await;
    let steve = yggdrasil::create_profile(&state, owner, "Steve")
        .await
        .unwrap();
    yggdrasil::create_profile(&state, owner, "Alex")
        .await
        .unwrap();

    let listed = async |name: &str| -> Vec<i64> {
        minecraft_profile_repo::list_cursor(
            state.writer_db(),
            minecraft_profile_repo::MinecraftProfileFilters {
                name: Some(name.to_owned()),
                ..Default::default()
            },
            PageLimit::new(10, 100),
            None,
            &state.runtime_config().yggdrasil().profile_name_policy,
        )
        .await
        .unwrap()
        .items
        .iter()
        .map(|profile| profile.id)
        .collect()
    };
    assert_eq!(listed("STEVE").await, [steve.id]);
    assert_eq!(listed("\u{17F}teve").await, Vec::<i64>::new());
}

#[actix_web::test]
async fn stale_profile_name_policy_cannot_override_a_committed_restriction() {
    let (admin, peer, _guard) = common::setup_instance_pair().await;
    let owner_id = owner(&peer, "rule-owner").await;
    let profile = yggdrasil::create_profile(&peer, owner_id, "Allowed")
        .await
        .unwrap();
    common::store_setting(&admin, YGGDRASIL_PROFILE_NAME_POLICY.key(), "[A-Za-z]+").await;
    assert!(
        peer.runtime_config()
            .yggdrasil()
            .profile_name_policy
            .is_valid("Player1")
    );

    let create = yggdrasil::create_profile(&peer, owner_id, "Player1")
        .await
        .unwrap_err();
    assert_eq!(
        create.api_error_code(),
        AsterErrorCode::MinecraftProfileNameInvalid
    );
    let rename = yggdrasil::rename_profile(&peer, ResourceWriter::Owner, profile, "Player2")
        .await
        .unwrap_err();
    assert_eq!(
        rename.api_error_code(),
        AsterErrorCode::MinecraftProfileNameInvalid
    );
    let stored = minecraft_profile_repo::list_by_user(admin.writer_db(), owner_id)
        .await
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Allowed");
}

/// The database itself refuses a second row with a name key already taken, past every check of
/// the services, and the error is classified as a unique violation through Forge.
#[actix_web::test]
async fn the_name_key_index_refuses_a_duplicate_insert() {
    let state = common::setup().await;
    let owner = owner(&state, "index-owner").await;
    yggdrasil::create_profile(&state, owner, "Steve")
        .await
        .unwrap();
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");

    let duplicate = aster_yggdrasil_model::entities::minecraft_profile::ActiveModel {
        user_id: Set(owner),
        uuid: Set(aster_forge_utils::id::new_short_token()),
        name: Set("STEVE".to_owned()),
        name_key: Set(minecraft_profile_repo::name_key("STEVE")),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(state.writer_db())
    .await
    .expect_err("a case-only duplicate must be refused by the index");
    assert_eq!(
        aster_forge_db::database_error_kind(&duplicate),
        Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint),
        "{duplicate}"
    );
}
