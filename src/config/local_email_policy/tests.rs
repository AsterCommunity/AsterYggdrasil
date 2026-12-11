use super::LocalEmailPolicy;
use crate::api::error_code::AsterErrorCode;
use crate::config::auth_runtime::{AUTH_LOCAL_EMAIL_ALLOWLIST, AUTH_LOCAL_EMAIL_BLOCKLIST};
use crate::config::test_support::snapshot;

/// The pre-adoption fixture's blocklist (MANIFEST §13) still blocks its domain.
#[test]
fn the_pre_adoption_blocklist_still_blocks_its_domain() {
    let policy = LocalEmailPolicy::build(&snapshot(&[(
        AUTH_LOCAL_EMAIL_BLOCKLIST.key(),
        r#"["blocked.example.org"]"#,
    )]))
    .unwrap();
    let error = policy.check("someone@blocked.example.org").unwrap_err();
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthEmailBlocked);
    policy.check("someone@example.org").unwrap();
}

#[test]
fn a_non_empty_allowlist_admits_only_its_entries() {
    let policy = LocalEmailPolicy::build(&snapshot(&[(
        AUTH_LOCAL_EMAIL_ALLOWLIST.key(),
        r#"["Ops@Example.com", "corp.example"]"#,
    )]))
    .unwrap();
    policy.check("ops@example.com").unwrap();
    policy.check("dev@corp.example").unwrap();
    let error = policy.check("dev@example.com").unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::AuthEmailNotAllowlisted
    );
}

/// A stored list with an invalid entry is refused with its key; neither the message nor the
/// debug output quotes the entry (it is personal data).
#[test]
fn an_invalid_stored_entry_is_refused_without_quoting_it() {
    let error = LocalEmailPolicy::build(&snapshot(&[(
        AUTH_LOCAL_EMAIL_BLOCKLIST.key(),
        r#"["not an email at all"]"#,
    )]))
    .unwrap_err();
    assert_eq!(error.key(), AUTH_LOCAL_EMAIL_BLOCKLIST.key());
    let rendered = format!("{error} {error:?}");
    assert!(!rendered.contains("not an email"), "{rendered}");
}
