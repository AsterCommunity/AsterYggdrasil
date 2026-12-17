//! The preflight's report: both kinds of refusal in one error, a failed check before either.

use aster_forge_db::DbError;
use aster_forge_db_migration::{NameKeyCollision, NameKeyColumnsError, NamedRow};
use sea_orm_migration::prelude::DbErr;

use super::combine;
use crate::m20261211_000001_lowercase_usernames::{CollisionGroup, LowercaseError};

fn usernames_refused() -> Result<(), LowercaseError> {
    Err(LowercaseError::Collisions(vec![CollisionGroup {
        lowercase: "alice".to_owned(),
        accounts: vec![(1, "Alice".to_owned()), (2, "alice".to_owned())],
    }]))
}

fn player_names_refused() -> Result<(), NameKeyColumnsError> {
    Err(NameKeyColumnsError::Refused {
        collisions: vec![NameKeyCollision {
            table: "minecraft_profiles",
            scope: Vec::new(),
            rows: vec![
                NamedRow {
                    id: 1,
                    name: "Steve".to_owned(),
                },
                NamedRow {
                    id: 2,
                    name: "steve".to_owned(),
                },
            ],
        }],
    })
}

fn report(result: Result<(), DbErr>) -> String {
    match result {
        Err(DbErr::Migration(report)) => report,
        other => panic!("a refusal, not {other:?}"),
    }
}

#[test]
fn both_refusals_are_reported_together() {
    let report = report(combine(usernames_refused(), player_names_refused()));

    for expected in [
        r#""alice": account 1 "Alice", account 2 "alice""#,
        r#"minecraft_profiles scope []: id 1 ("Steve"), id 2 ("steve")"#,
        "UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;",
        "Nothing was changed on any database",
    ] {
        assert!(
            report.contains(expected),
            "{expected} missing from {report}"
        );
    }
}

#[test]
fn either_refusal_alone_is_reported() {
    assert!(report(combine(usernames_refused(), Ok(()))).contains(r#""alice": account 1"#));
    assert!(report(combine(Ok(()), player_names_refused())).contains(r#"id 2 ("steve")"#));
    assert!(combine(Ok(()), Ok(())).is_ok());
}

#[test]
fn a_check_that_could_not_run_comes_before_any_refusal() {
    let failed = combine(
        usernames_refused(),
        Err(NameKeyColumnsError::TableMissing {
            table: "minecraft_profiles",
        }),
    );
    let report = report(failed);
    assert!(
        report.contains("minecraft_profiles does not exist") && !report.contains("alice"),
        "{report}"
    );

    let failed = combine(
        Err(LowercaseError::Database(DbError::from(DbErr::Custom(
            "connection lost".to_owned(),
        )))),
        player_names_refused(),
    );
    assert!(
        !matches!(&failed, Err(DbErr::Migration(report)) if report.contains("steve")),
        "{failed:?}"
    );
}
