use std::time::Duration;

use super::links::{
    CONTACT_CHANGE, PASSWORD_RESET, REGISTER_ACTIVATION, map_confirmed_email_write_error,
    retry_after_seconds,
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
fn retry_after_rounds_up_to_a_whole_second() {
    assert_eq!(retry_after_seconds(Duration::from_millis(10)), 1);
    assert_eq!(retry_after_seconds(Duration::from_secs(42)), 42);
}

#[tokio::test]
async fn a_unique_violation_on_the_confirmed_address_means_another_owner() {
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
    let db = crate::runtime::test_support::memory_database().await.db;
    let first = crate::db::repository::user_repo::create(
        &db,
        crate::runtime::test_support::wall_now(),
        "owner-a",
        "a@example.test",
        "hash",
        aster_yggdrasil_model::types::user::UserRole::User,
    )
    .await
    .unwrap();
    crate::db::repository::user_repo::create(
        &db,
        crate::runtime::test_support::wall_now(),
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
