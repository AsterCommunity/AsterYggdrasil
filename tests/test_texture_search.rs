//! Texture text search (`q`) on the public library, the owner's wardrobe and
//! the admin library listing, against whichever backend
//! `ASTER_TEST_DATABASE_BACKEND` selects: matching on display name, tag and
//! uploader name, relevance ordering and ranked cursors, case, accents and
//! Chinese text, wildcard and SQL-looking input, visibility and moderation
//! filtering (including stale index entries), index maintenance on insert,
//! update and delete, and migration reversibility.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

#[macro_use]
mod common;

use actix_web::http::StatusCode;
use actix_web::test;
use aster_forge_api::PageLimit;
use aster_forge_auth::sessions::Actor;
use aster_forge_db::ExecuteSql as _;
use aster_yggdrasil::db::repository::{
    account_profile_repo, minecraft_texture_repo, minecraft_texture_tag_repo, texture_blob_repo,
    texture_library_round_repo, wardrobe_item_repo,
};
use aster_yggdrasil::entities::{account_profile, minecraft_texture};
use aster_yggdrasil::runtime::AccountRuntimeState as _;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::ops::audit::AuditRequestInfo;
use aster_yggdrasil::services::texture::{
    self, AdminTextureLibraryListFilter, TextureListPosition, WardrobeTextureListFilter,
};
use aster_yggdrasil::services::user::admin::{self, AdminUpdateUserInput};
use aster_yggdrasil::types::user::UserRole;
use aster_yggdrasil::types::yggdrasil::{
    MinecraftTextureLibraryRoundOrigin, MinecraftTextureLibraryRoundStatus, MinecraftTextureModel,
    MinecraftTextureType, MinecraftTextureVisibility,
};
use chrono::{Duration, Utc};
use sea_orm::{ActiveModelTrait, ConnectionTrait, DbBackend, EntityTrait, Set};
use serde_json::Value;

/// Library state of a fixture texture.
#[derive(Clone, Copy, Debug)]
enum Listing {
    /// Public and published: visible in the public library.
    Published,
    /// Public with a round in this non-published status.
    Public(MinecraftTextureLibraryRoundStatus),
    /// Public, never submitted.
    PublicUnsubmitted,
    /// Private, with a published round left over (must still stay hidden).
    PrivateWithPublishedRound,
}

struct Fixture {
    state: AppState,
    next_hash: u64,
    base_time: chrono::DateTime<Utc>,
}

impl Fixture {
    async fn new() -> Self {
        Self {
            state: common::setup().await,
            next_hash: 0,
            base_time: aster_yggdrasil::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read")
                - Duration::days(1),
        }
    }

    fn backend(&self) -> DbBackend {
        self.state.writer_db().get_database_backend()
    }

    async fn user(&self, username: &str) -> i64 {
        common::accounts::create_account(
            &self.state,
            username,
            &format!("{username}@example.test"),
            UserRole::User,
        )
        .await
        .id()
    }

    async fn set_profile_display_name(&self, user_id: i64, display_name: &str) {
        let profile = account_profile_repo::find_by_id(self.state.writer_db(), user_id)
            .await
            .unwrap()
            .expect("every test account has its profile row");
        let mut active: account_profile::ActiveModel = profile.into();
        active.display_name = Set(Some(display_name.to_string()));
        active.updated_at = Set(aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"));
        account_profile_repo::update(self.state.writer_db(), active)
            .await
            .unwrap();
    }

    /// Renames account `user_id` as an administrator on the command line would.
    async fn rename_user(&self, user_id: i64, username: &str) {
        admin::update_user(
            &self.state,
            Actor::Offline,
            user_id,
            AdminUpdateUserInput {
                username: Some(username.to_string()),
                ..Default::default()
            },
            &AuditRequestInfo {
                ip_address: None,
                user_agent: None,
            },
        )
        .await
        .expect("the account should rename");
    }

    async fn tag(&self, name: &str) -> i64 {
        let now = aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        minecraft_texture_tag_repo::create(
            self.state.writer_db(),
            minecraft_texture_tag_repo::CreateMinecraftTextureTag {
                name,
                normalized_name: &name.to_lowercase(),
                color: "#336699",
                sort_order: 0,
            },
            now,
        )
        .await
        .unwrap()
        .id
    }

    /// Creates a wardrobe texture of `owner` named `display_name`, in the
    /// given library state, tagged with `tag_ids`. `age_minutes` sets
    /// `updated_at` (older textures sort later).
    async fn texture(
        &mut self,
        owner: i64,
        display_name: Option<&str>,
        listing: Listing,
        tag_ids: &[i64],
        age_minutes: i64,
    ) -> i64 {
        let now = aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        self.next_hash += 1;
        let hash = format!("{:064x}", self.next_hash);
        let visibility = match listing {
            Listing::PrivateWithPublishedRound => MinecraftTextureVisibility::Private,
            _ => MinecraftTextureVisibility::Public,
        };
        let round = match listing {
            Listing::Published | Listing::PrivateWithPublishedRound => {
                Some(MinecraftTextureLibraryRoundStatus::Published)
            }
            Listing::Public(status) => Some(status),
            Listing::PublicUnsubmitted => None,
        };
        let txn = aster_forge_db::transaction::begin_write(self.state.writer_db())
            .await
            .unwrap();
        let blob = texture_blob_repo::create(
            &txn,
            texture_blob_repo::CreateTextureBlob {
                hash: &hash,
                storage_key: &format!("{}/{hash}.png", &hash[..2]),
                mime_type: "image/png",
                file_size: 1,
            },
            now,
        )
        .await
        .unwrap();
        let asset = minecraft_texture_repo::create(
            &txn,
            minecraft_texture_repo::CreateMinecraftTexture {
                user_id: owner,
                texture_type: MinecraftTextureType::Skin,
                blob_id: blob.id,
                width: 64,
                height: 64,
                texture_model: MinecraftTextureModel::Default,
                visibility,
            },
            now,
        )
        .await
        .unwrap();
        wardrobe_item_repo::create(&txn, &asset, display_name, now)
            .await
            .unwrap();
        if !tag_ids.is_empty() {
            minecraft_texture_tag_repo::replace_texture_tags(&txn, asset.id, tag_ids, now)
                .await
                .unwrap();
        }
        if let Some(status) = round {
            texture_library_round_repo::create_round(
                &txn,
                asset.id,
                MinecraftTextureLibraryRoundOrigin::UserSubmission,
                status,
                aster_yggdrasil::runtime::clock::system_clock()
                    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                    .expect("the system clock should read"),
                None,
            )
            .await
            .unwrap();
        }
        aster_forge_db::transaction::commit(txn).await.unwrap();
        let stamp = self.base_time - Duration::minutes(age_minutes);
        let mut row: minecraft_texture::ActiveModel =
            minecraft_texture::Entity::find_by_id(asset.id)
                .one(self.state.writer_db())
                .await
                .unwrap()
                .unwrap()
                .into();
        row.created_at = Set(stamp);
        row.updated_at = Set(stamp);
        row.update(self.state.writer_db()).await.unwrap();
        asset.id
    }

    async fn public(&self, q: &str) -> Vec<i64> {
        self.public_page(q, 100, None).await.0
    }

    async fn public_page(
        &self,
        q: &str,
        limit: u64,
        after: Option<TextureListPosition>,
    ) -> (Vec<i64>, u64, Option<TextureListPosition>) {
        let page = texture::list_public_texture_library_cursor(
            &self.state,
            PageLimit::new(limit, 100),
            after,
            WardrobeTextureListFilter {
                search: Some(q.to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_or_else(|error| panic!("public search for {q:?} failed: {error:?}"));
        (
            page.items.iter().map(|item| item.id).collect(),
            page.total,
            page.next_cursor.map(|cursor| TextureListPosition {
                updated_at: cursor.value,
                id: cursor.id,
                rank: cursor.rank,
            }),
        )
    }

    async fn wardrobe(&self, owner: i64, q: &str) -> Vec<i64> {
        texture::list_wardrobe_textures_cursor(
            &self.state,
            owner,
            PageLimit::new(100, 100),
            None,
            WardrobeTextureListFilter {
                search: Some(q.to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .items
        .iter()
        .map(|item| item.id)
        .collect()
    }

    async fn admin(&self, q: &str) -> Vec<i64> {
        texture::list_admin_texture_library_textures_cursor(
            &self.state,
            PageLimit::new(100, 100),
            None,
            AdminTextureLibraryListFilter {
                search: Some(q.to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .items
        .iter()
        .map(|item| item.id)
        .collect()
    }
}

#[actix_web::test]
async fn search_matches_display_name_tag_and_uploader_ranked_by_field() {
    let mut fx = Fixture::new().await;
    let alice = fx.user("alice").await;
    let slayer = fx.user("dragonslayer").await;
    let rider = fx.user("rider").await;
    fx.set_profile_display_name(rider, "Dragon Rider").await;
    let fire = fx.tag("Dragonfire").await;

    // Ages make every tier contain items in a known order; an older name match
    // still outranks a newer tag or uploader match.
    let named_old = fx
        .texture(alice, Some("Crimson Dragon"), Listing::Published, &[], 50)
        .await;
    let named_new = fx
        .texture(alice, Some("Dragon Scale"), Listing::Published, &[], 40)
        .await;
    let tagged = fx
        .texture(alice, Some("Plain"), Listing::Published, &[fire], 1)
        .await;
    let by_username = fx
        .texture(slayer, Some("Ocean"), Listing::Published, &[], 3)
        .await;
    let by_profile = fx
        .texture(rider, Some("Forest"), Listing::Published, &[], 2)
        .await;
    let both_name_and_tag = fx
        .texture(alice, Some("Dragon Tail"), Listing::Published, &[fire], 45)
        .await;
    let unrelated = fx
        .texture(alice, Some("Ocean Blue"), Listing::Published, &[], 0)
        .await;

    let results = fx.public("dragon").await;
    assert_eq!(
        results,
        vec![
            named_new,
            both_name_and_tag,
            named_old,
            tagged,
            by_profile,
            by_username
        ],
        "display name, then tag, then uploader; newest first within a tier"
    );
    assert!(!results.contains(&unrelated));

    assert_eq!(fx.public("Crimson").await, vec![named_old]);
    assert_eq!(fx.public("fire").await, vec![tagged, both_name_and_tag]);
    assert_eq!(fx.public("slayer").await, vec![by_username]);
    assert_eq!(fx.public("Rider").await, vec![by_profile]);
    // E-mail addresses are never searched.
    assert!(fx.public("example.test").await.is_empty());
}

#[actix_web::test]
async fn matching_is_case_insensitive_and_phrase_based() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("caseowner").await;
    let big = fx
        .texture(owner, Some("Big Red Dragon"), Listing::Published, &[], 0)
        .await;

    for q in [
        "big red dragon",
        "BIG RED DRAGON",
        "bIg ReD",
        "red dragon",
        "Dragon",
    ] {
        assert_eq!(fx.public(q).await, vec![big], "{q:?}");
    }
    // The query is one phrase: words out of order do not match.
    assert!(fx.public("dragon red").await.is_empty());
    assert!(fx.public("blue dragon").await.is_empty());
    // One- and two-character queries (the LIKE path) follow the same rules.
    assert_eq!(fx.public("R").await, vec![big]);
    assert_eq!(fx.public("bI").await, vec![big]);
    assert!(fx.public("zq").await.is_empty());
}

#[actix_web::test]
async fn accented_text_matches_itself_and_accents_follow_the_backend() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("accentowner").await;
    let cafe = fx
        .texture(owner, Some("Café Crème"), Listing::Published, &[], 0)
        .await;

    assert_eq!(fx.public("Café").await, vec![cafe]);
    assert_eq!(fx.public("café crème").await, vec![cafe]);
    assert_eq!(fx.public("CAF").await, vec![cafe]);
    assert_eq!(fx.public("é").await, vec![cafe]);
    if fx.backend() != DbBackend::MySql {
        // SQLite FTS (no diacritic removal) and PostgreSQL ILIKE are
        // accent-sensitive; MySQL follows the column collation.
        assert!(fx.public("cafe creme").await.is_empty());
    }
}

#[actix_web::test]
async fn chinese_names_tags_and_uploaders_are_searchable() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("hanzi").await;
    fx.set_profile_display_name(owner, "墨染画师").await;
    let ancient = fx.tag("古风").await;
    let dragon = fx
        .texture(owner, Some("龙之皮肤"), Listing::Published, &[], 0)
        .await;
    let robe = fx
        .texture(owner, Some("长衫"), Listing::Published, &[ancient], 1)
        .await;

    // Three or more characters use the index; one or two the LIKE path.
    assert_eq!(fx.public("龙之皮").await, vec![dragon]);
    assert_eq!(fx.public("龙之皮肤").await, vec![dragon]);
    assert_eq!(fx.public("皮肤").await, vec![dragon]);
    assert_eq!(fx.public("龙").await, vec![dragon]);
    assert_eq!(fx.public("古风").await, vec![robe]);
    assert_eq!(fx.public("墨染画师").await, vec![dragon, robe]);
    assert_eq!(fx.public("画师").await, vec![dragon, robe]);
    assert!(fx.public("皮肤猫").await.is_empty());
}

#[actix_web::test]
async fn wildcards_quotes_and_sql_are_literal_text() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("literal").await;
    let percent = fx
        .texture(owner, Some("100% Cotton_Tee"), Listing::Published, &[], 0)
        .await;
    let quoted = fx
        .texture(
            owner,
            Some(r#"Quote's "Fancy" \Skin"#),
            Listing::Published,
            &[],
            1,
        )
        .await;
    let plain = fx
        .texture(owner, Some("Plain Cotton Tee"), Listing::Published, &[], 2)
        .await;

    assert_eq!(fx.public("%").await, vec![percent]);
    assert_eq!(fx.public("100%").await, vec![percent]);
    assert_eq!(fx.public("_").await, vec![percent]);
    assert_eq!(fx.public("n_T").await, vec![percent], "_ is not a wildcard");
    assert_eq!(fx.public("Cotton").await, vec![percent, plain]);
    assert_eq!(fx.public("'").await, vec![quoted]);
    assert_eq!(fx.public(r#""Fancy""#).await, vec![quoted]);
    assert_eq!(fx.public(r"\Skin").await, vec![quoted]);
    assert_eq!(fx.public(r"\").await, vec![quoted]);

    for q in [
        "' OR 1=1 --",
        "' OR '1'='1",
        "\"; DROP TABLE users; --",
        "dragon\" OR \"x",
        "NEAR(cotton tee)",
        "cotton AND tee",
        "cotton OR tee",
        "cot*",
        "*",
        "-cotton",
        "+cotton",
        "^cotton",
        "name:cotton",
        "(cotton",
        "cotton)",
        "@@",
        "~cotton",
        "<>",
        "%%%",
        "\\%",
        "\0",
    ] {
        // Expected: exactly the names containing `q` as literal text (the
        // uploader name "literal" contains none of these).
        let needle = q.to_lowercase();
        let expected = [
            (percent, "100% Cotton_Tee"),
            (quoted, r#"Quote's "Fancy" \Skin"#),
            (plain, "Plain Cotton Tee"),
        ]
        .into_iter()
        .filter(|(_, name)| name.to_lowercase().contains(&needle))
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
        assert_eq!(fx.public(q).await, expected, "{q:?}");
    }
    let accounts = fx
        .state
        .accounts()
        .accounts()
        .count_in(
            fx.state.writer_db(),
            &aster_forge_auth::accounts::AccountFilter::default(),
            None,
        )
        .await
        .expect("the account table must survive SQL-looking queries");
    assert_eq!(accounts, 1);
}

#[actix_web::test]
async fn pagination_walks_ranked_results_without_gaps_or_duplicates() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("pager").await;
    let tag = fx.tag("Pagetag").await;
    let mut expected = Vec::new();
    // Name tier: three with distinct ages plus two sharing one timestamp, so
    // the id tie breaker is exercised.
    for (name, age) in [
        ("page a", 10),
        ("page b", 20),
        ("page c", 20),
        ("page d", 30),
    ] {
        expected.push((
            fx.texture(owner, Some(name), Listing::Published, &[], age)
                .await,
            3,
            age,
        ));
    }
    for age in [0, 5] {
        expected.push((
            fx.texture(owner, Some("other"), Listing::Published, &[tag], age)
                .await,
            2,
            age,
        ));
    }
    let mut ordered = expected.clone();
    ordered.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then(left.2.cmp(&right.2))
            .then(right.0.cmp(&left.0))
    });
    let ordered = ordered.into_iter().map(|(id, ..)| id).collect::<Vec<_>>();

    for limit in [1_u64, 2, 4, 6, 7] {
        let mut collected = Vec::new();
        let mut after = None;
        loop {
            let (ids, total, next) = fx.public_page("page", limit, after).await;
            assert_eq!(total, 6, "limit {limit}");
            assert!(u64::try_from(ids.len()).unwrap() <= limit);
            collected.extend(ids);
            match next {
                Some(position) => {
                    assert!(position.rank.is_some(), "search cursors carry the rank");
                    after = Some(position);
                }
                None => break,
            }
        }
        assert_eq!(collected, ordered, "limit {limit}");
    }
}

#[actix_web::test]
async fn search_cursor_without_rank_is_rejected_below_the_api() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("rankless").await;
    let id = fx
        .texture(owner, Some("Rankless One"), Listing::Published, &[], 0)
        .await;
    fx.texture(owner, Some("Rankless Two"), Listing::Published, &[], 1)
        .await;
    let error = texture::list_public_texture_library_cursor(
        &fx.state,
        PageLimit::new(10, 100),
        Some(TextureListPosition {
            updated_at: aster_yggdrasil::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read"),
            id,
            rank: None,
        }),
        WardrobeTextureListFilter {
            search: Some("rankless".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect_err("a search page cannot continue from a rank-less position");
    assert_eq!(error.status_code(), StatusCode::BAD_REQUEST);
}

#[actix_web::test]
async fn public_search_never_returns_hidden_textures() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("hider").await;
    let other = fx.user("stranger").await;
    let visible = fx
        .texture(owner, Some("Shadow Visible"), Listing::Published, &[], 0)
        .await;
    let mut hidden = Vec::new();
    for listing in [
        Listing::PrivateWithPublishedRound,
        Listing::PublicUnsubmitted,
        Listing::Public(MinecraftTextureLibraryRoundStatus::PendingReview),
        Listing::Public(MinecraftTextureLibraryRoundStatus::Rejected),
        Listing::Public(MinecraftTextureLibraryRoundStatus::Withdrawn),
    ] {
        hidden.push(
            fx.texture(owner, Some("Shadow Hidden"), listing, &[], 1)
                .await,
        );
    }
    let foreign_private = fx
        .texture(
            other,
            Some("Shadow Foreign"),
            Listing::PrivateWithPublishedRound,
            &[],
            2,
        )
        .await;

    assert_eq!(fx.public("shadow").await, vec![visible]);
    // The owner sees all of their own textures, never another user's.
    let mut own = fx.wardrobe(owner, "shadow").await;
    own.sort_unstable();
    let mut expected_own = hidden.clone();
    expected_own.push(visible);
    expected_own.sort_unstable();
    assert_eq!(own, expected_own);
    assert_eq!(fx.wardrobe(other, "shadow").await, vec![foreign_private]);
    // The admin listing covers every collected texture.
    assert_eq!(fx.admin("shadow").await.len(), hidden.len() + 2);
}

#[actix_web::test]
async fn stale_sqlite_index_entries_cannot_leak_hidden_textures() {
    let mut fx = Fixture::new().await;
    if fx.backend() != DbBackend::Sqlite {
        // Only SQLite keeps a separate index table that could hold a stale
        // row; the server databases' indexes are part of the table itself.
        return;
    }
    let owner = fx.user("staleowner").await;
    let private = fx
        .texture(
            owner,
            Some("Ocean"),
            Listing::PrivateWithPublishedRound,
            &[],
            0,
        )
        .await;
    let wardrobe = wardrobe_item_repo::find_by_texture(fx.state.writer_db(), private)
        .await
        .unwrap()
        .unwrap();
    // Corrupt the index on purpose: claim the private texture is named
    // "Volcano" and add an entry for a wardrobe row that does not exist.
    fx.state
        .writer_db()
        .execute_unprepared_sql(
            &format!(
                "UPDATE wardrobe_items_search_fts SET display_name = 'Volcano' WHERE rowid = {}",
                wardrobe.id
            ),
            None,
        )
        .await
        .unwrap();
    fx.state
        .writer_db()
        .execute_unprepared_sql(
            "INSERT INTO wardrobe_items_search_fts(rowid, display_name) VALUES (999999, 'Volcano')",
            None,
        )
        .await
        .unwrap();

    assert!(fx.public("volcano").await.is_empty());
    assert_eq!(fx.wardrobe(owner, "volcano").await, vec![private]);
}

#[actix_web::test]
async fn indexes_follow_inserts_updates_and_deletes() {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let mut fx = Fixture::new().await;
    let owner = fx.user("phoenixowner").await;
    let tag = fx.tag("Emberglow").await;

    let texture_id = fx
        .texture(owner, Some("Phoenix Wing"), Listing::Published, &[tag], 0)
        .await;
    assert_eq!(fx.public("phoenix").await, vec![texture_id], "insert");
    assert_eq!(fx.public("ember").await, vec![texture_id]);
    assert_eq!(fx.public("phoenixowner").await, vec![texture_id]);

    wardrobe_item_repo::update_display_name(fx.state.writer_db(), texture_id, Some("Griffin Wing"))
        .await
        .unwrap();
    assert!(fx.public("phoenix w").await.is_empty(), "renamed away");
    assert_eq!(fx.public("griffin").await, vec![texture_id], "renamed to");
    wardrobe_item_repo::update_display_name(fx.state.writer_db(), texture_id, None)
        .await
        .unwrap();
    assert!(fx.public("griffin").await.is_empty(), "name cleared");

    let tag_row = minecraft_texture_tag_repo::find_by_id(fx.state.writer_db(), tag)
        .await
        .unwrap()
        .unwrap();
    minecraft_texture_tag_repo::update(
        fx.state.writer_db(),
        tag_row,
        minecraft_texture_tag_repo::UpdateMinecraftTextureTag {
            name: Some("Frostbite".to_string()),
            normalized_name: Some("frostbite".to_string()),
            ..Default::default()
        },
        now,
    )
    .await
    .unwrap();
    assert!(fx.public("ember").await.is_empty(), "tag renamed away");
    assert_eq!(fx.public("frost").await, vec![texture_id], "tag renamed to");

    fx.rename_user(owner, "glacierowner").await;
    assert!(
        fx.public("phoenixowner").await.is_empty(),
        "user renamed away"
    );
    assert_eq!(
        fx.public("glacier").await,
        vec![texture_id],
        "user renamed to"
    );

    fx.set_profile_display_name(owner, "Aurora").await;
    assert_eq!(fx.public("aurora").await, vec![texture_id]);
    fx.set_profile_display_name(owner, "Borealis").await;
    assert!(fx.public("aurora").await.is_empty());

    if fx.backend() == DbBackend::Sqlite {
        assert_eq!(
            sqlite_fts_rows(&fx, "minecraft_texture_tags_search_fts").await,
            1
        );
    }
    texture::delete_texture_library_tag(&fx.state, tag)
        .await
        .unwrap();
    assert!(fx.public("frost").await.is_empty(), "tag deleted");
    if fx.backend() == DbBackend::Sqlite {
        assert_eq!(
            sqlite_fts_rows(&fx, "minecraft_texture_tags_search_fts").await,
            0
        );
    }

    if fx.backend() == DbBackend::Sqlite {
        assert_eq!(sqlite_fts_rows(&fx, "wardrobe_items_search_fts").await, 1);
    }
    // Leaving the wardrobe deletes the wardrobe row the name index points at.
    wardrobe_item_repo::delete_for_texture(fx.state.writer_db(), texture_id)
        .await
        .unwrap();
    assert!(
        fx.public("glacier").await.is_empty(),
        "wardrobe entry deleted"
    );
    if fx.backend() == DbBackend::Sqlite {
        assert_eq!(
            sqlite_fts_rows(&fx, "wardrobe_items_search_fts").await,
            0,
            "the delete trigger removes the index row"
        );
    }
}

async fn sqlite_fts_rows(fx: &Fixture, table: &str) -> i64 {
    fx.state
        .writer_db()
        .query_one_raw(sea_orm::Statement::from_string(
            DbBackend::Sqlite,
            format!("SELECT COUNT(*) FROM {table}"),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index::<i64>(0)
        .unwrap()
}

#[actix_web::test]
async fn owner_and_admin_listings_rank_the_same_way() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("rankowner").await;
    let tag = fx.tag("Stormcall").await;
    let tagged = fx
        .texture(owner, Some("Calm"), Listing::PublicUnsubmitted, &[tag], 0)
        .await;
    let named = fx
        .texture(
            owner,
            Some("Storm Cloak"),
            Listing::PublicUnsubmitted,
            &[],
            9,
        )
        .await;
    assert_eq!(fx.wardrobe(owner, "storm").await, vec![named, tagged]);
    assert_eq!(fx.admin("storm").await, vec![named, tagged]);
}

/// Up-only: the search migration sits below the irreversible account adoption,
/// so it can no longer be rolled back on its own. The missing-index refusal is
/// covered by the readiness unit tests in `src/db/texture_search.rs`.
#[actix_web::test]
async fn migrated_search_indexes_are_ready_and_survive_a_migration_rerun() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("migrator").await;
    let texture_id = fx
        .texture(owner, Some("Rebuilt Name"), Listing::Published, &[], 0)
        .await;
    aster_yggdrasil::db::texture_search::ensure_texture_search_ready(fx.state.writer_db())
        .await
        .expect("a migrated database must have every search index");

    // Re-running the migrator on an up-to-date database changes nothing, and rows
    // written on either side of it stay searchable.
    aster_yggdrasil_migration::Migrator::run(
        fx.state.writer_db(),
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .expect("re-running the migrations must be a no-op");
    let later = fx
        .texture(owner, Some("Rebuilt Later"), Listing::Published, &[], 1)
        .await;
    aster_yggdrasil::db::texture_search::ensure_texture_search_ready(fx.state.writer_db())
        .await
        .expect("the search indexes must still be complete");
    assert_eq!(fx.public("rebuilt").await, vec![texture_id, later]);
}

// ---------------------------------------------------------------------------
// HTTP contract: `q`, `after_rank`, validation
// ---------------------------------------------------------------------------

async fn get_json<S, B>(app: &S, uri: &str) -> (StatusCode, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let response =
        test::call_service(app, crate::common::request::get().uri(uri).to_request()).await;
    let status = response.status();
    let body = test::read_body(response).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn ids(body: &Value) -> Vec<i64> {
    body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect()
}

#[actix_web::test]
async fn http_search_pages_with_rank_cursor_and_validates_parameters() {
    let mut fx = Fixture::new().await;
    let owner = fx.user("httpowner").await;
    let first = fx
        .texture(owner, Some("Lantern One"), Listing::Published, &[], 0)
        .await;
    let second = fx
        .texture(owner, Some("Lantern Two"), Listing::Published, &[], 1)
        .await;
    let other = fx
        .texture(owner, Some("Moon"), Listing::Published, &[], 2)
        .await;
    let app = create_test_app!(fx.state.clone());
    let base = "/api/v1/texture-library/textures";

    let (status, body) = get_json(&app, &format!("{base}?q=lantern&limit=1")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), vec![first]);
    assert_eq!(body["data"]["total"], 2);
    let cursor = &body["data"]["next_cursor"];
    assert_eq!(cursor["rank"], 3);
    let next = format!(
        "{base}?q=lantern&limit=1&after_updated_at={}&after_id={}&after_rank={}",
        urlencoding::encode(cursor["value"].as_str().unwrap()),
        cursor["id"],
        cursor["rank"]
    );
    let (status, body) = get_json(&app, &next).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body), vec![second]);
    assert!(body["data"]["next_cursor"].is_null());

    // Blank `q` is no search: everything, newest first, rank-less cursor.
    for blank in ["", "%20%20"] {
        let (status, body) = get_json(&app, &format!("{base}?q={blank}&limit=2")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(ids(&body), vec![first, second]);
        assert_eq!(body["data"]["total"], 3);
        assert!(body["data"]["next_cursor"].get("rank").is_none(), "{body}");
    }
    let (_, body) = get_json(&app, &format!("{base}?limit=5")).await;
    assert_eq!(ids(&body), vec![first, second, other]);

    // Longest accepted query, then one character too many.
    let longest = "a".repeat(96);
    let (status, body) = get_json(&app, &format!("{base}?q={longest}")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(ids(&body).is_empty());
    let (status, body) = get_json(&app, &format!("{base}?q={longest}a")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let longest_cjk = "龙".repeat(96);
    let (status, body) = get_json(
        &app,
        &format!("{base}?q={}", urlencoding::encode(&longest_cjk)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "length counts characters: {body}");

    // SQL-looking input through the real query string.
    let (status, body) = get_json(
        &app,
        &format!("{base}?q={}", urlencoding::encode("' OR 1=1; --")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(ids(&body).is_empty());

    // Cursor shape must match the query.
    let stamp = urlencoding::encode("2026-01-01T00:00:00Z").into_owned();
    for (query, reason) in [
        (
            format!("q=lantern&after_updated_at={stamp}&after_id=1"),
            "search cursor without rank",
        ),
        (
            format!("after_updated_at={stamp}&after_id=1&after_rank=3"),
            "rank without search",
        ),
        ("q=lantern&after_rank=3".to_string(), "rank alone"),
        (
            format!("q=lantern&after_updated_at={stamp}&after_id=1&after_rank=-1"),
            "negative rank",
        ),
        (
            format!("q=lantern&after_updated_at={stamp}&after_id=0&after_rank=3"),
            "non-positive id",
        ),
    ] {
        let (status, body) = get_json(&app, &format!("{base}?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{reason}: {body}");
    }
}
