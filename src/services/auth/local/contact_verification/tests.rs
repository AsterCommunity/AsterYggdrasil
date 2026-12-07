use std::time::Duration;

use aster_forge_auth::verification::{MAX_COOLDOWN_SECS, MAX_LIFETIME_SECS};

use super::links::{
    CONTACT_CHANGE, PASSWORD_RESET, REGISTER_ACTIVATION, cooldown_period, link_lifetime,
    map_confirmed_email_write_error, retry_after_seconds,
};
use crate::api::error_code::AsterErrorCode;

#[test]
fn purposes_are_distinct_reverse_dns_names() {
    let purposes = [REGISTER_ACTIVATION, PASSWORD_RESET, CONTACT_CHANGE];
    let names = purposes.each_ref().map(|purpose| purpose.as_str());
    for name in names {
        assert!(name.starts_with("com.astercosm.yggdrasil."), "{name}");
    }
    assert_ne!(names[0], names[1]);
    assert_ne!(names[1], names[2]);
    assert_ne!(names[0], names[2]);
}

#[test]
fn runtime_intervals_are_clamped_to_what_forge_stores() {
    assert_eq!(link_lifetime(3_600).unwrap().as_secs(), 3_600);
    assert_eq!(link_lifetime(0).unwrap().as_secs(), 1);
    assert_eq!(
        link_lifetime(u64::MAX).unwrap().as_secs(),
        MAX_LIFETIME_SECS
    );
    assert_eq!(cooldown_period(60).unwrap().as_secs(), 60);
    assert_eq!(cooldown_period(0).unwrap().as_secs(), 1);
    assert_eq!(
        cooldown_period(u64::MAX).unwrap().as_secs(),
        MAX_COOLDOWN_SECS
    );
    assert_eq!(retry_after_seconds(Duration::from_millis(10)), 1);
    assert_eq!(retry_after_seconds(Duration::from_secs(42)), 42);
}

#[tokio::test]
async fn a_unique_violation_on_the_confirmed_address_means_another_owner() {
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
    let db = crate::runtime::test_support::memory_database().await.db;
    let first = crate::db::repository::user_repo::create(
        &db,
        aster_forge_utils::time::Clock::now(&aster_forge_utils::time::SystemClock),
        "owner-a",
        "a@example.test",
        "hash",
        aster_yggdrasil_model::types::user::UserRole::User,
    )
    .await
    .unwrap();
    crate::db::repository::user_repo::create(
        &db,
        aster_forge_utils::time::Clock::now(&aster_forge_utils::time::SystemClock),
        "owner-b",
        "b@example.test",
        "hash",
        aster_yggdrasil_model::types::user::UserRole::User,
    )
    .await
    .unwrap();
    let db_error = aster_yggdrasil_model::entities::user::Entity::update_many()
        .col_expr(
            aster_yggdrasil_model::entities::user::Column::Email,
            sea_orm::sea_query::Expr::value("b@example.test"),
        )
        .filter(aster_yggdrasil_model::entities::user::Column::Id.eq(first.id))
        .exec(&db)
        .await
        .expect_err("the confirmed address is unique");
    let error = map_confirmed_email_write_error(db_error);
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthEmailExists);

    // A message mentioning uniqueness is never classified by its text.
    let error = map_confirmed_email_write_error(sea_orm::DbErr::Custom(
        "UNIQUE constraint failed: users.email".to_owned(),
    ));
    assert_eq!(error.api_error_code(), AsterErrorCode::DatabaseError);
}
