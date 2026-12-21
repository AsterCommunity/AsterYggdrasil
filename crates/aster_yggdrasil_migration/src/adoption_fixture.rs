//! Legacy rows, written in the shape the last release left them, before the adoption migrations.
//!
//! The synthetic fixtures of this crate's adoption tests and the application's upgrade tests
//! write the same shape, so the module is `pub` behind the `test-support` feature (the crate's
//! own tests reach it under `cfg(test)`). A fixture migrates a fresh database up to
//! [`FIRST_ADOPTION_MIGRATION`] or [`FIRST_INFRASTRUCTURE_IMPORT`], writes these rows, and hands
//! the database to the production migration run.
#![expect(
    clippy::panic,
    clippy::expect_used,
    reason = "Test-only fixture rows behind the test-support feature (build.rs refuses a release-profile build with it): a write that fails must panic the seeding test with the offending table and error, and the clock is the system clock whose read cannot fail in a fixture."
)]

use chrono::{DateTime, TimeDelta, Utc};
use sea_orm_migration::prelude::{Alias, Expr, Query};
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

/// The first adoption migration: a run stopped before it leaves the legacy shape a fixture
/// writes its rows into.
pub const FIRST_ADOPTION_MIGRATION: &str = "m20261211_000001_lowercase_usernames";

/// The first infrastructure import: a run stopped before it leaves the complete legacy shape
/// (the legacy `system_config`, `audit_logs`, `mail_outbox`, `runtime_leases`,
/// `scheduled_tasks` and `background_tasks` tables all in place) that
/// [`write_infrastructure_fixture`] writes its rows into.
pub const FIRST_INFRASTRUCTURE_IMPORT: &str = "m20261210_000001_import_system_config";

/// One legacy account to write.
pub struct NewUser {
    /// The legacy primary key; also drives the derived email and public id.
    pub id: i64,
    /// The legacy username, spelled as the legacy table stored it (mixed case included).
    pub username: &'static str,
    /// The legacy `role` value: `user`, `admin` or `operator`.
    pub role: &'static str,
    /// The legacy `status` value: `active` or `disabled`.
    pub status: &'static str,
    /// Whether the legacy address counts as verified.
    pub verified: bool,
    /// Whether the next sign-in must change the password.
    pub must_change_password: bool,
    /// The session version the legacy launcher tokens carry.
    pub session_version: i64,
    /// An address awaiting confirmation through the legacy activation flow.
    pub pending_email: Option<&'static str>,
}

impl NewUser {
    /// An active, verified user at session version 1.
    pub const fn new(id: i64, username: &'static str) -> Self {
        Self {
            id,
            username,
            role: "user",
            status: "active",
            verified: true,
            must_change_password: false,
            session_version: 1,
            pending_email: None,
        }
    }
}

/// A canonical public id for `id`: 32 lowercase hex digits, version 4, RFC 4122 variant.
pub fn public_uuid(id: i64) -> String {
    format!("{id:012x}4000a000{id:012x}")
}

/// The synthetic legacy accounts of the upgrade fixture: every state the legacy table can
/// hold (an admin, a plain user, an unverified account, a disabled one at session version 2,
/// a must-change-password account and an operator with a pending email).
pub fn upgrade_users() -> [NewUser; 6] {
    [
        NewUser {
            role: "admin",
            ..NewUser::new(1, "Alice_Admin")
        },
        NewUser::new(2, "BobBuilder"),
        NewUser {
            verified: false,
            ..NewUser::new(3, "FrankPending")
        },
        NewUser {
            status: "disabled",
            session_version: 2,
            ..NewUser::new(4, "EveDisabled")
        },
        NewUser {
            must_change_password: true,
            ..NewUser::new(5, "henry_temp")
        },
        NewUser {
            role: "operator",
            pending_email: Some("ivy.new@example.org"),
            ..NewUser::new(6, "IvyOperator")
        },
    ]
}

/// Writes the complete upgrade fixture onto a database already in the legacy shape (a run
/// stopped before [`FIRST_ADOPTION_MIGRATION`]): the [`upgrade_users`], Bob's profile, and
/// the state around the accounts (an operator scope, a panel session, an activation token
/// and two invitations).
pub async fn write_upgrade_fixture(db: &DatabaseConnection) {
    for entry in upgrade_users() {
        user(db, &entry).await;
    }
    profile(db, 2, "Bob the Builder").await;
    around(db, 6, 3, 1).await;
}

/// Inserts one row of `values` into `table`.
async fn insert(db: &DatabaseConnection, table: &str, values: Vec<(&str, Expr)>) {
    let (columns, values): (Vec<_>, Vec<_>) = values.into_iter().unzip();
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new(table))
        .columns(columns.into_iter().map(Alias::new))
        .values_panic(values);
    db.execute(&insert)
        .await
        .unwrap_or_else(|error| panic!("insert into {table}: {error}"));
}

/// Writes the legacy account.
pub async fn user(db: &DatabaseConnection, user: &NewUser) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "users",
        vec![
            ("id", Expr::val(user.id)),
            ("public_uuid", Expr::val(public_uuid(user.id))),
            ("username", Expr::val(user.username)),
            (
                "email",
                Expr::val(format!(
                    "{}.{}@example.org",
                    user.username.to_ascii_lowercase(),
                    user.id
                )),
            ),
            (
                "password_hash",
                Expr::val(format!(
                    "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$hash-of-{}",
                    user.id
                )),
            ),
            ("role", Expr::val(user.role)),
            ("status", Expr::val(user.status)),
            ("session_version", Expr::val(user.session_version)),
            ("email_verified_at", Expr::val(user.verified.then_some(now))),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
            ("pending_email", Expr::val(user.pending_email)),
            ("must_change_password", Expr::val(user.must_change_password)),
        ],
    )
    .await;
}

/// The legacy profile row of `user`.
pub async fn profile(db: &DatabaseConnection, user: i64, display_name: &str) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "user_profiles",
        vec![
            ("user_id", Expr::val(user)),
            ("display_name", Expr::val(display_name)),
            ("avatar_source", Expr::val("none")),
            ("avatar_version", Expr::val(0)),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
        ],
    )
    .await;
}

/// The legacy state around the accounts: an operator scope, a panel session, an activation
/// token and two invitations (one accepted, one pending).
pub async fn around(db: &DatabaseConnection, operator: i64, unverified: i64, admin: i64) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "user_operator_scopes",
        vec![
            ("user_id", Expr::val(operator)),
            (
                "scope",
                Expr::val("com.astercosm.yggdrasil.permission.admin.audit"),
            ),
            ("created_at", Expr::val(now)),
        ],
    )
    .await;
    insert(
        db,
        "auth_sessions",
        vec![
            ("id", Expr::val("session-1")),
            ("user_id", Expr::val(admin)),
            ("current_refresh_jti", Expr::val("jti-1")),
            ("refresh_expires_at", Expr::val(now)),
            ("created_at", Expr::val(now)),
            ("last_seen_at", Expr::val(now)),
        ],
    )
    .await;
    insert(
        db,
        "contact_verification_tokens",
        vec![
            ("user_id", Expr::val(unverified)),
            ("channel", Expr::val("email")),
            ("purpose", Expr::val("register_activation")),
            ("target", Expr::val("pending@example.org")),
            ("token_hash", Expr::val("a".repeat(64))),
            ("expires_at", Expr::val(now)),
            ("created_at", Expr::val(now)),
        ],
    )
    .await;
    for (id, status, accepted) in [(1_i64, "accepted", Some(operator)), (2, "pending", None)] {
        insert(
            db,
            "user_invitations",
            vec![
                ("id", Expr::val(id)),
                ("email", Expr::val(format!("invitee{id}@example.org"))),
                ("token_hash", Expr::val(id.to_string().repeat(64))),
                ("status", Expr::val(status)),
                ("invited_by", Expr::val(admin)),
                ("accepted_user_id", Expr::val(accepted)),
                ("expires_at", Expr::val(now)),
                ("created_at", Expr::val(now)),
                ("updated_at", Expr::val(now)),
            ],
        )
        .await;
    }
}

/// One legacy external sign-in provider to write.
pub struct NewProvider {
    /// The legacy primary key; also drives the derived key, client id and display name.
    pub id: i64,
    /// The legacy `provider_kind` value (for example `github` or `oauth2`).
    pub kind: &'static str,
    /// Whether the provider accepts sign-ins in the legacy build.
    pub enabled: bool,
    /// Whether a first sign-in may create the local account.
    pub auto_provision: bool,
    /// Whether a verified address may auto-link an existing account.
    pub auto_link: bool,
    /// The legacy plaintext client secret; `None` writes a NULL column.
    pub client_secret: Option<&'static str>,
    /// The claim naming the upstream subject; `None` leaves the legacy column NULL.
    pub subject_claim: Option<&'static str>,
}

/// Writes the legacy provider: client id `client-<id>`, the rest at the admin form's defaults.
pub async fn provider(db: &DatabaseConnection, provider: &NewProvider) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "external_auth_providers",
        vec![
            ("id", Expr::val(provider.id)),
            ("key", Expr::val(format!("provider-{}", provider.id))),
            (
                "display_name",
                Expr::val(format!("Provider {}", provider.id)),
            ),
            ("provider_kind", Expr::val(provider.kind)),
            ("protocol", Expr::val("oauth2")),
            ("options", Expr::val("{}")),
            ("client_id", Expr::val(format!("client-{}", provider.id))),
            ("client_secret", Expr::val(provider.client_secret)),
            ("scopes", Expr::val("openid email profile")),
            ("enabled", Expr::val(provider.enabled)),
            ("auto_provision_enabled", Expr::val(provider.auto_provision)),
            (
                "auto_link_verified_email_enabled",
                Expr::val(provider.auto_link),
            ),
            ("require_email_verified", Expr::val(true)),
            ("subject_claim", Expr::val(provider.subject_claim)),
            (
                "email_claim",
                Expr::val(provider.subject_claim.map(|_| "email")),
            ),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
        ],
    )
    .await;
}

/// Writes a legacy identity `id` linking `user` to `provider`, subject `subject-<id>`.
pub async fn identity(db: &DatabaseConnection, id: i64, user: i64, provider: i64) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    insert(
        db,
        "external_auth_identities",
        vec![
            ("id", Expr::val(id)),
            ("user_id", Expr::val(user)),
            ("provider_id", Expr::val(provider)),
            ("identity_namespace", Expr::val("https://github.com")),
            ("subject", Expr::val(format!("subject-{id}"))),
            (
                "email_snapshot",
                Expr::val(format!("linked{id}@example.org")),
            ),
            ("display_name_snapshot", Expr::val(format!("Linked {id}"))),
            ("created_at", Expr::val(now)),
            ("updated_at", Expr::val(now)),
            ("last_login_at", Expr::val(Some(now))),
        ],
    )
    .await;
}

/// The signing key a release stored as plaintext PEM: the upgrade seals it, and the sealed form
/// must open back to exactly these bytes. The import and the seal never parse the key, so the
/// fixture text stands in for a real one; the application's own upgrade test signs with a real
/// key it generates.
pub const LEGACY_SIGNING_KEY_PEM: &str =
    "-----BEGIN PRIVATE KEY-----\nMIIfixture\n-----END PRIVATE KEY-----\n";

/// The public key published beside [`LEGACY_SIGNING_KEY_PEM`], as the legacy setting stored it.
pub const LEGACY_SIGNING_PUBLIC_KEY_PEM: &str =
    "-----BEGIN PUBLIC KEY-----\nMIIfixture-pub\n-----END PUBLIC KEY-----\n";

/// Writes the complete infrastructure fixture onto a database in the legacy shape (a run stopped
/// before [`FIRST_INFRASTRUCTURE_IMPORT`]): audit rows with multi-line, quoted and non-ASCII
/// values, the settings of an installation that configured its signing key and SMTP password,
/// outbox mail in every status, an expired lease, scheduled tasks in the legacy namespace, and
/// background tasks whose history rows the import must not copy. `at` stamps every row; the
/// upgrade's repairs touch only the settings whose value they rewrite.
pub async fn write_infrastructure_fixture(db: &DatabaseConnection, at: DateTime<Utc>) {
    let later = at
        .checked_add_signed(TimeDelta::try_seconds(1).expect("one second"))
        .expect("one second after the fixture instant");
    let next_day = at
        .checked_add_signed(TimeDelta::try_days(1).expect("one day"))
        .expect("one day after the fixture instant");
    let expired = at
        .checked_sub_signed(TimeDelta::try_hours(1).expect("one hour"))
        .expect("one hour before the fixture instant");
    for (id, user, action, entity_type, entity_id, entity_name, details, ip, agent, created) in [
        (
            1_i64,
            0_i64,
            "texture.upload",
            "minecraft_texture",
            Some(42_i64),
            Some("Hash \"quoted\" \\backslash"),
            Some("line one\nline two\ttab\r\nlast"),
            Some("203.0.113.9"),
            Some("launcher/1.0 (fixture)"),
            at,
        ),
        (2, 2, "auth.signin", "", None, None, None, None, None, later),
        (
            3,
            999_999_999_999,
            "a-64-character-action-string-that-fills-the-whole-column-v!!!!",
            "an-entity-type-of-exactly-sixty-four-characters-filling-the-colu",
            Some(i64::MAX),
            Some(
                "entity-0000000100020003000400050006000700080009000a000b000c000d000e000f0010001100120013001400150016001700180019001a001b001c001d001e001f0020002100220023002400250026002700280029002a002b002c002d002e002f0030003100320033003400350036003700380039003a003b003c003d",
            ),
            Some("emoji \u{1f383} unicode 中文 \u{1} control and 'single quotes'"),
            Some("2001:db8::1"),
            Some("agent"),
            next_day,
        ),
        (
            4,
            0,
            "system.sweep",
            "runtime",
            Some(0),
            Some("sweep-0"),
            Some(""),
            Some(""),
            Some(""),
            at,
        ),
    ] {
        insert(
            db,
            "audit_logs",
            vec![
                ("id", Expr::val(id)),
                ("user_id", Expr::val(user)),
                ("action", Expr::val(action)),
                ("entity_type", Expr::val(entity_type)),
                ("entity_id", Expr::val(entity_id)),
                ("entity_name", Expr::val(entity_name)),
                ("details", Expr::val(details)),
                ("ip_address", Expr::val(ip)),
                ("user_agent", Expr::val(agent)),
                ("created_at", Expr::val(created)),
            ],
        )
        .await;
    }

    for (key, value) in [
        (
            "branding_title",
            "Seed \"Craft\" site \u{2713}\nsecond line",
        ),
        ("auth_allow_user_registration", "true"),
        ("auth_register_activation_enabled", "false"),
        ("auth_local_email_blocklist", "[\"blocked.example.org\"]"),
        ("mail_outbox_dispatch_interval_secs", "2"),
        ("mail_smtp_password", "smtp-s3cret \"quoted\" end"),
        ("task_retention_hours", "24"),
        ("yggdrasil_signature_private_key", LEGACY_SIGNING_KEY_PEM),
        (
            "yggdrasil_signature_public_key",
            LEGACY_SIGNING_PUBLIC_KEY_PEM,
        ),
    ] {
        insert(
            db,
            "system_config",
            vec![
                ("key", Expr::val(key)),
                ("value", Expr::val(value)),
                ("category", Expr::val("general")),
                ("description", Expr::val("fixture of a stored setting")),
                ("updated_at", Expr::val(at)),
            ],
        )
        .await;
    }

    for (id, template, to, to_name, payload, status, attempts, next, sent, error) in [
        (
            1_i64,
            "texture_review_approved",
            "alice@example.org",
            Some("Alice"),
            "{\"url\":\"https://skins.test/t/1\",\"note\":\"line\\nbreaks \\\"quoted\\\"\"}",
            "sent",
            1_i64,
            at,
            Some(later),
            None,
        ),
        (
            2,
            "custom_notice",
            "bob@example.org",
            None,
            "{\"body\":\"still deliverable\"}",
            "pending",
            0,
            next_day,
            None,
            None,
        ),
        (
            3,
            "register_activation",
            "carol@example.org",
            None,
            "{\"token\":\"dead-link-token\"}",
            "pending",
            2,
            at,
            None,
            Some("smtp 454"),
        ),
        (
            4,
            "password_reset",
            "dave@example.org",
            None,
            "{\"token\":\"another-dead-link\"}",
            "retry",
            5,
            expired,
            None,
            Some("smtp 550"),
        ),
        (
            5,
            "custom_notice",
            "eve@example.org",
            None,
            "{\"body\":\"claimed mid-flight\"}",
            "processing",
            1,
            at,
            None,
            None,
        ),
        (
            6,
            "user_invitation",
            "frank@example.org",
            None,
            "{\"token\":\"void-invitation\"}",
            "pending",
            0,
            next_day,
            None,
            None,
        ),
        (
            7,
            "contact_change_confirmation",
            "ivy@example.org",
            None,
            "{\"token\":\"void-confirmation\"}",
            "retry",
            3,
            at,
            None,
            Some("smtp 421"),
        ),
    ] {
        insert(
            db,
            "mail_outbox",
            vec![
                ("id", Expr::val(id)),
                ("template_code", Expr::val(template)),
                ("to_address", Expr::val(to)),
                ("to_name", Expr::val(to_name)),
                ("payload_json", Expr::val(payload)),
                ("status", Expr::val(status)),
                ("attempt_count", Expr::val(attempts)),
                ("next_attempt_at", Expr::val(next)),
                (
                    "processing_started_at",
                    Expr::val((status == "processing").then_some(at)),
                ),
                ("sent_at", Expr::val(sent)),
                ("last_error", Expr::val(error)),
                ("created_at", Expr::val(at)),
                ("updated_at", Expr::val(later)),
            ],
        )
        .await;
    }

    insert(
        db,
        "runtime_leases",
        vec![
            ("lease_id", Expr::val("legacy-maintenance")),
            ("owner_id", Expr::val("instance-stopped-by-the-upgrade")),
            ("expires_at", Expr::val(expired)),
            ("last_renewed_at", Expr::val(expired)),
            ("created_at", Expr::val(expired)),
            ("updated_at", Expr::val(expired)),
        ],
    )
    .await;

    for (id, name, display, next) in [
        (
            1_i64,
            "refresh_builtin_previews",
            "Refresh builtin previews",
            next_day,
        ),
        (2, "texture_maintenance", "Texture maintenance", at),
    ] {
        insert(
            db,
            "scheduled_tasks",
            vec![
                ("task_id", Expr::val(id)),
                ("namespace", Expr::val("aster_yggdrasil")),
                ("task_name", Expr::val(name)),
                ("display_name", Expr::val(display)),
                ("next_run_at", Expr::val(next)),
                ("claim_owner_id", Expr::val(Option::<&str>::None)),
                ("claim_expires_at", Expr::val(Option::<DateTime<Utc>>::None)),
                ("last_claimed_at", Expr::val(Option::<DateTime<Utc>>::None)),
                ("last_finished_at", Expr::val(Option::<DateTime<Utc>>::None)),
                ("created_at", Expr::val(at)),
                ("updated_at", Expr::val(later)),
            ],
        )
        .await;
    }

    for (id, kind, status, display, token, result, finished) in [
        (
            3_i64,
            "texture_preview_generate",
            "succeeded",
            "Preview for hash aa11",
            1_i64,
            Some("{\"preview\":\"aa11.png\"}"),
            Some(later),
        ),
        (
            4,
            "texture_preview_generate",
            "succeeded",
            "Preview for hash bb22",
            1,
            Some("{\"preview\":\"bb22.png\"}"),
            Some(later),
        ),
        (
            17,
            "texture_preview_generate",
            "pending",
            "Preview for hash cc33",
            0,
            None,
            None,
        ),
        (
            99,
            "system_runtime",
            "succeeded",
            "Scheduled run of texture_maintenance",
            1,
            Some("{\"ran\":true}"),
            Some(later),
        ),
    ] {
        insert(
            db,
            "background_tasks",
            vec![
                ("id", Expr::val(id)),
                ("kind", Expr::val(kind)),
                ("status", Expr::val(status)),
                ("creator_user_id", Expr::val(Option::<i64>::None)),
                ("display_name", Expr::val(display)),
                (
                    "payload_json",
                    Expr::val("{\"hash\":\"cc33\",\"model\":\"default\"}"),
                ),
                ("result_json", Expr::val(result)),
                ("runtime_json", Expr::val(Option::<&str>::None)),
                (
                    "steps_json",
                    Expr::val(Some("[{\"step\":\"render\",\"ok\":true}]")),
                ),
                ("progress_current", Expr::val(4_i64)),
                ("progress_total", Expr::val(4_i64)),
                ("status_text", Expr::val(Option::<&str>::None)),
                ("attempt_count", Expr::val(1_i64)),
                ("max_attempts", Expr::val(3_i64)),
                ("next_run_at", Expr::val(at)),
                ("processing_token", Expr::val(token)),
                (
                    "processing_started_at",
                    Expr::val(Option::<DateTime<Utc>>::None),
                ),
                (
                    "last_heartbeat_at",
                    Expr::val(Option::<DateTime<Utc>>::None),
                ),
                ("lease_expires_at", Expr::val(Option::<DateTime<Utc>>::None)),
                ("started_at", Expr::val(finished)),
                ("finished_at", Expr::val(finished)),
                ("last_error", Expr::val(Option::<&str>::None)),
                ("failure_can_retry", Expr::val(Option::<bool>::None)),
                ("expires_at", Expr::val(next_day)),
                ("created_at", Expr::val(at)),
                ("updated_at", Expr::val(later)),
            ],
        )
        .await;
    }
}
