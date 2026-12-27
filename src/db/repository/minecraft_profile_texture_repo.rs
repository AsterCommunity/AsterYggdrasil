//! Minecraft profile current texture binding repository.

use crate::db::repository::minecraft_texture_repo::{self, TextureAsset};
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::{
    minecraft_profile_texture::{self, Entity as MinecraftProfileTexture},
    minecraft_texture::{self, Entity as MinecraftTexture},
    texture_blob,
};
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Select, Set,
};

/// A profile's current texture binding paired with the bound texture record.
#[derive(Debug, Clone)]
pub struct ProfileTexture {
    /// The binding row connecting a profile to a texture of one slot type.
    pub binding: minecraft_profile_texture::Model,
    /// The texture record the binding points at.
    pub texture: crate::db::repository::minecraft_texture_repo::TextureAsset,
}

/// Input for binding a texture into one of a profile's texture slots.
#[derive(Debug, Clone)]
pub struct UpsertMinecraftProfileTexture {
    /// Profile receiving the texture.
    pub profile_id: i64,
    /// Texture to bind into the slot.
    pub texture_id: i64,
    /// Slot type (skin, cape, ...) the texture is bound to; one binding per type per profile.
    pub texture_type: MinecraftTextureType,
}

/// Binds a texture into a profile's slot, replacing any existing binding for that slot type.
///
/// The texture is loaded before anything is written, so a dangling `texture_id`
/// is a `record_not_found` error that leaves the slot unchanged. The write is a
/// single `INSERT ... ON CONFLICT (profile_id, texture_type) DO UPDATE`, so
/// concurrent binds of an empty slot cannot fail on the slot's unique index
/// (the last writer wins) and a concurrent unbind cannot make it miss its row.
/// Statement errors keep their classified kind: a texture or profile deleted
/// between the read and the write surfaces as `ForeignKeyConstraint`.
pub async fn upsert_for_profile<C: ConnectionTrait>(
    db: &C,
    input: UpsertMinecraftProfileTexture,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<ProfileTexture> {
    let texture = minecraft_texture_repo::find_by_id(db, input.texture_id)
        .await?
        .ok_or_else(|| AsterError::record_not_found(format!("texture '{}'", input.texture_id)))?;
    MinecraftProfileTexture::insert(minecraft_profile_texture::ActiveModel {
        profile_id: Set(input.profile_id),
        texture_id: Set(input.texture_id),
        texture_type: Set(input.texture_type),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    })
    .on_conflict(
        OnConflict::columns([
            minecraft_profile_texture::Column::ProfileId,
            minecraft_profile_texture::Column::TextureType,
        ])
        .update_columns([
            minecraft_profile_texture::Column::TextureId,
            minecraft_profile_texture::Column::UpdatedAt,
        ])
        .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(AsterError::from)?;
    let binding = find_binding_by_profile_and_type(db, input.profile_id, input.texture_type)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found(format!(
                "profile #{} {:?} binding",
                input.profile_id, input.texture_type
            ))
        })?;
    // A concurrent bind may have replaced the slot after this write; the
    // returned texture must be the one the returned binding points at.
    let texture = if binding.texture_id == texture.id {
        texture
    } else {
        minecraft_texture_repo::find_by_id(db, binding.texture_id)
            .await?
            .ok_or_else(|| {
                AsterError::record_not_found(format!("texture '{}'", binding.texture_id))
            })?
    };
    Ok(ProfileTexture { binding, texture })
}

/// Rebinds one slot from `from_texture_id` to `to_texture_id` only while the
/// slot still points at `from_texture_id`.
///
/// Returns `false` without writing when the slot was cleared or rebound to a
/// different texture since the caller's snapshot, so maintenance scans never
/// overwrite a newer player choice.
pub async fn rebind_if_current<C: ConnectionTrait>(
    db: &C,
    profile_id: i64,
    texture_type: MinecraftTextureType,
    from_texture_id: i64,
    to_texture_id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let result = MinecraftProfileTexture::update_many()
        .col_expr(
            minecraft_profile_texture::Column::TextureId,
            sea_orm::sea_query::Expr::value(to_texture_id),
        )
        .col_expr(
            minecraft_profile_texture::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(minecraft_profile_texture::Column::ProfileId.eq(profile_id))
        .filter(minecraft_profile_texture::Column::TextureType.eq(texture_type))
        .filter(minecraft_profile_texture::Column::TextureId.eq(from_texture_id))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Loads a profile's current binding for one texture slot type.
///
/// Returns `None` when the slot is empty.
pub async fn find_by_profile_and_type<C: ConnectionTrait>(
    db: &C,
    profile_id: i64,
    texture_type: MinecraftTextureType,
) -> Result<Option<ProfileTexture>> {
    // The (profile_id, texture_type) unique index allows at most one row.
    Ok(load_profile_textures(
        db,
        MinecraftProfileTexture::find()
            .filter(minecraft_profile_texture::Column::ProfileId.eq(profile_id))
            .filter(minecraft_profile_texture::Column::TextureType.eq(texture_type)),
    )
    .await?
    .into_iter()
    .next())
}

/// Lists every texture binding of a profile, ordered by texture type ascending.
pub async fn list_by_profile<C: ConnectionTrait>(
    db: &C,
    profile_id: i64,
) -> Result<Vec<ProfileTexture>> {
    load_profile_textures(
        db,
        MinecraftProfileTexture::find()
            .filter(minecraft_profile_texture::Column::ProfileId.eq(profile_id))
            .order_by_asc(minecraft_profile_texture::Column::TextureType),
    )
    .await
}

/// Lists every profile texture binding across all profiles, ordered by binding id ascending.
pub async fn list_all<C: ConnectionTrait>(db: &C) -> Result<Vec<ProfileTexture>> {
    load_profile_textures(
        db,
        MinecraftProfileTexture::find().order_by_asc(minecraft_profile_texture::Column::Id),
    )
    .await
}

/// Lists every profile binding whose texture content hash matches `hash`, ordered by binding
/// id ascending.
///
/// Used to find which profiles reference a texture before deletion or invalidation.
pub async fn list_by_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<Vec<ProfileTexture>> {
    load_profile_textures(
        db,
        MinecraftProfileTexture::find()
            .filter(minecraft_texture_repo::blob_hash_condition(hash))
            .order_by_asc(minecraft_profile_texture::Column::Id),
    )
    .await
}

/// Whether any profile currently binds a texture backed by an active blob
/// generation of `hash`: the protocol-consumption grant of the Yggdrasil byte
/// route's serving judgment (see
/// [`crate::services::texture::serving_texture_blob_by_hash`]). Bindings are
/// judged on the binding alone (publicness is the library round), because protocol uploads
/// default to `Private` and launchers constantly load Private-bound skins.
/// One indexed statement so a per-request judgment stays cheap.
pub async fn hash_has_active_binding<C: ConnectionTrait>(db: &C, hash: &str) -> Result<bool> {
    MinecraftProfileTexture::find()
        .filter(
            minecraft_profile_texture::Column::TextureId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(minecraft_texture::Column::Id)
                    .from(minecraft_texture::Entity)
                    .and_where(
                        minecraft_texture::Column::BlobId
                            .in_subquery(minecraft_texture_repo::active_blob_ids_for_hash(hash)),
                    )
                    .to_owned(),
            ),
        )
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|binding| binding.is_some())
}

/// Counts how many profiles currently bind the given texture.
pub async fn count_by_texture_id<C: ConnectionTrait>(db: &C, texture_id: i64) -> Result<u64> {
    MinecraftProfileTexture::find()
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Lists every profile binding pointing at the given texture, ordered by binding id ascending.
pub async fn list_by_texture_id<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Vec<ProfileTexture>> {
    load_profile_textures(
        db,
        MinecraftProfileTexture::find()
            .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
            .order_by_asc(minecraft_profile_texture::Column::Id),
    )
    .await
}

/// Runs a binding query with each binding's texture and blob joined in the
/// same statement, preserving the query's ordering.
///
/// One statement replaces the former per-row texture/blob reads (an N+1 that
/// deletion ran while holding the asset row lock) and cannot observe a
/// binding whose texture or blob vanished between reads. Both joins follow
/// non-null foreign keys, so a missing side means a corrupt row.
async fn load_profile_textures<C: ConnectionTrait>(
    db: &C,
    query: Select<MinecraftProfileTexture>,
) -> Result<Vec<ProfileTexture>> {
    query
        .find_also_related(MinecraftTexture)
        .and_also_related(texture_blob::Entity)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .into_iter()
        .map(|(binding, texture, blob)| {
            let (Some(texture), Some(blob)) = (texture, blob) else {
                return Err(AsterError::record_not_found(format!(
                    "texture '{}' of profile binding #{}",
                    binding.texture_id, binding.id
                )));
            };
            Ok(ProfileTexture {
                binding,
                texture: TextureAsset::from_parts(texture, blob),
            })
        })
        .collect()
}

/// Removes every profile binding pointing at the given texture, returning the removed
/// bindings.
///
/// Not transactional: each binding is deleted in its own statement, so callers should wrap
/// this in a transaction when atomicity matters.
pub async fn delete_by_texture_id<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Vec<ProfileTexture>> {
    let bindings = list_by_texture_id(db, texture_id).await?;
    for binding in &bindings {
        MinecraftProfileTexture::delete_by_id(binding.binding.id)
            .exec(db)
            .await
            .map_aster_err(AsterError::database_operation)?;
    }
    Ok(bindings)
}

/// Clears one texture slot of a profile only while it still points at
/// `texture_id`, returning whether a binding was removed.
///
/// A rebind updates the binding row in place, so deleting by binding id after
/// an earlier read could remove a texture bound concurrently. The condition on
/// `texture_id` makes the delete apply to exactly the binding the caller read.
pub async fn delete_binding_if_current<C: ConnectionTrait>(
    db: &C,
    profile_id: i64,
    texture_type: MinecraftTextureType,
    texture_id: i64,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let result = MinecraftProfileTexture::delete_many()
        .filter(minecraft_profile_texture::Column::ProfileId.eq(profile_id))
        .filter(minecraft_profile_texture::Column::TextureType.eq(texture_type))
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}

async fn find_binding_by_profile_and_type<C: ConnectionTrait>(
    db: &C,
    profile_id: i64,
    texture_type: MinecraftTextureType,
) -> Result<Option<minecraft_profile_texture::Model>> {
    MinecraftProfileTexture::find()
        .filter(minecraft_profile_texture::Column::ProfileId.eq(profile_id))
        .filter(minecraft_profile_texture::Column::TextureType.eq(texture_type))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]
mod tests {
    use super::{
        UpsertMinecraftProfileTexture, delete_binding_if_current, find_by_profile_and_type,
        list_all, list_by_profile, list_by_texture_id, rebind_if_current, upsert_for_profile,
    };
    use crate::db::repository::{
        minecraft_profile_repo, minecraft_texture_repo, texture_blob_repo,
    };
    use crate::errors::AsterError;
    use aster_yggdrasil_model::types::{
        user::UserRole,
        yggdrasil::{MinecraftTextureModel, MinecraftTextureType},
    };

    struct Fixture {
        /// Keeps the state (and its database) alive for the fixture's connection.
        _state: crate::runtime::AppState,
        db: sea_orm::DatabaseConnection,
        user_id: i64,
    }

    impl Fixture {
        async fn new() -> Self {
            let state = crate::runtime::test_support::setup_state().await;
            let user_id = crate::runtime::test_support::create_account(
                &state,
                "binding-owner",
                "binding-owner@example.test",
                UserRole::User,
            )
            .await
            .id();
            let db = state.writer_db().clone();
            Self {
                _state: state,
                db,
                user_id,
            }
        }

        async fn profile(&self, uuid_digit: char, name: &str) -> i64 {
            let now = crate::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read");
            minecraft_profile_repo::create(
                &self.db,
                self.user_id,
                &uuid_digit.to_string().repeat(32),
                name,
                MinecraftTextureModel::Default,
                "skin,cape",
                now,
            )
            .await
            .unwrap()
            .id
        }

        async fn texture(&self, hash: &str, texture_type: MinecraftTextureType) -> i64 {
            let now = crate::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read");
            let blob = texture_blob_repo::create(
                &self.db,
                texture_blob_repo::CreateTextureBlob {
                    hash,
                    storage_key: &format!("{}/{hash}.png", &hash[..2]),
                    mime_type: "image/png",
                    file_size: 4,
                },
                now,
            )
            .await
            .unwrap();
            aster_forge_db::transaction::with_transaction(&self.db, async |txn| {
                minecraft_texture_repo::create(
                    txn,
                    minecraft_texture_repo::CreateMinecraftTexture {
                        user_id: self.user_id,
                        texture_type,
                        blob_id: blob.id,
                        width: 64,
                        height: 64,
                        texture_model: MinecraftTextureModel::Default,
                    },
                    now,
                )
                .await
            })
            .await
            .unwrap()
            .id
        }

        async fn bind(
            &self,
            profile_id: i64,
            texture_id: i64,
            texture_type: MinecraftTextureType,
        ) -> crate::errors::Result<super::ProfileTexture> {
            let now = crate::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read");
            upsert_for_profile(
                &self.db,
                UpsertMinecraftProfileTexture {
                    profile_id,
                    texture_id,
                    texture_type,
                },
                now,
            )
            .await
        }

        async fn bound_texture(&self, profile_id: i64, texture_type: MinecraftTextureType) -> i64 {
            find_by_profile_and_type(&self.db, profile_id, texture_type)
                .await
                .unwrap()
                .unwrap()
                .binding
                .texture_id
        }
    }

    #[tokio::test]
    async fn upsert_replaces_slot_in_place_and_rejects_missing_texture_without_writing() {
        let fx = Fixture::new().await;
        let profile = fx.profile('a', "Binder").await;
        let first = fx.texture("aa01", MinecraftTextureType::Skin).await;
        let second = fx.texture("bb02", MinecraftTextureType::Skin).await;

        let inserted = fx
            .bind(profile, first, MinecraftTextureType::Skin)
            .await
            .unwrap();
        assert_eq!(inserted.texture.id, first);
        assert_eq!(inserted.texture.blob.id, inserted.texture.blob_id);

        let replaced = fx
            .bind(profile, second, MinecraftTextureType::Skin)
            .await
            .unwrap();
        assert_eq!(replaced.binding.id, inserted.binding.id);
        assert_eq!(replaced.binding.created_at, inserted.binding.created_at);
        assert_eq!(replaced.binding.texture_id, second);
        assert_eq!(replaced.texture.id, second);
        assert_eq!(replaced.texture.hash, "bb02");

        let error = fx
            .bind(profile, i64::MAX, MinecraftTextureType::Skin)
            .await
            .unwrap_err();
        assert!(matches!(error, AsterError::RecordNotFound(_)));
        assert_eq!(
            fx.bound_texture(profile, MinecraftTextureType::Skin).await,
            second
        );

        // Statement failures keep their classified kind for callers.
        let error = fx
            .bind(i64::MAX, second, MinecraftTextureType::Skin)
            .await
            .unwrap_err();
        assert_eq!(
            error.database_error_kind(),
            Some(aster_forge_db::DatabaseErrorKind::ForeignKeyConstraint)
        );
    }

    #[tokio::test]
    async fn rebind_if_current_only_moves_slots_still_on_the_snapshot_texture() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let fx = Fixture::new().await;
        let profile = fx.profile('b', "Rebinder").await;
        let duplicate = fx.texture("cc03", MinecraftTextureType::Skin).await;
        let canonical = fx.texture("dd04", MinecraftTextureType::Skin).await;
        let player_choice = fx.texture("ee05", MinecraftTextureType::Skin).await;
        fx.bind(profile, duplicate, MinecraftTextureType::Skin)
            .await
            .unwrap();

        // The player switches the slot after the maintenance snapshot.
        fx.bind(profile, player_choice, MinecraftTextureType::Skin)
            .await
            .unwrap();
        assert!(
            !rebind_if_current(
                &fx.db,
                profile,
                MinecraftTextureType::Skin,
                duplicate,
                canonical,
                now
            )
            .await
            .unwrap()
        );
        assert_eq!(
            fx.bound_texture(profile, MinecraftTextureType::Skin).await,
            player_choice
        );

        // An empty slot is not recreated either.
        assert!(
            !rebind_if_current(
                &fx.db,
                profile,
                MinecraftTextureType::Cape,
                duplicate,
                canonical,
                now
            )
            .await
            .unwrap()
        );
        assert!(
            find_by_profile_and_type(&fx.db, profile, MinecraftTextureType::Cape)
                .await
                .unwrap()
                .is_none()
        );

        assert!(
            rebind_if_current(
                &fx.db,
                profile,
                MinecraftTextureType::Skin,
                player_choice,
                canonical,
                now
            )
            .await
            .unwrap()
        );
        assert_eq!(
            fx.bound_texture(profile, MinecraftTextureType::Skin).await,
            canonical
        );
    }

    #[tokio::test]
    async fn conditional_unbind_keeps_a_slot_rebound_since_the_read() {
        let fx = Fixture::new().await;
        let profile = fx.profile('c', "Unbinder").await;
        let read = fx.texture("ff06", MinecraftTextureType::Skin).await;
        let rebound = fx.texture("ab07", MinecraftTextureType::Skin).await;
        fx.bind(profile, read, MinecraftTextureType::Skin)
            .await
            .unwrap();
        // The slot is rebound after the unbind read it.
        fx.bind(profile, rebound, MinecraftTextureType::Skin)
            .await
            .unwrap();

        assert!(
            !delete_binding_if_current(&fx.db, profile, MinecraftTextureType::Skin, read)
                .await
                .unwrap()
        );
        assert_eq!(
            fx.bound_texture(profile, MinecraftTextureType::Skin).await,
            rebound
        );
        assert!(
            delete_binding_if_current(&fx.db, profile, MinecraftTextureType::Skin, rebound)
                .await
                .unwrap()
        );
        assert!(
            find_by_profile_and_type(&fx.db, profile, MinecraftTextureType::Skin)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn binding_lists_join_texture_and_blob_in_binding_order() {
        let fx = Fixture::new().await;
        let first_profile = fx.profile('c', "ListOne").await;
        let second_profile = fx.profile('d', "ListTwo").await;
        let shared = fx.texture("ff06", MinecraftTextureType::Skin).await;
        let cape = fx.texture("ab07", MinecraftTextureType::Cape).await;
        let mut expected = Vec::new();
        for (profile, texture, texture_type) in [
            (second_profile, shared, MinecraftTextureType::Skin),
            (first_profile, cape, MinecraftTextureType::Cape),
            (first_profile, shared, MinecraftTextureType::Skin),
        ] {
            let bound = fx.bind(profile, texture, texture_type).await.unwrap();
            expected.push((bound.binding.id, texture));
        }

        let all = list_all(&fx.db).await.unwrap();
        assert_eq!(
            all.iter()
                .map(|row| (row.binding.id, row.texture.id))
                .collect::<Vec<_>>(),
            expected
        );
        for row in &all {
            assert_eq!(row.binding.texture_id, row.texture.id);
            assert_eq!(row.texture.blob.id, row.texture.blob_id);
            assert_eq!(row.texture.hash, row.texture.blob.hash);
        }

        let by_texture = list_by_texture_id(&fx.db, shared).await.unwrap();
        assert_eq!(
            by_texture
                .iter()
                .map(|row| row.binding.profile_id)
                .collect::<Vec<_>>(),
            vec![second_profile, first_profile]
        );
        let by_profile = list_by_profile(&fx.db, first_profile).await.unwrap();
        assert_eq!(
            by_profile
                .iter()
                .map(|row| row.binding.texture_type)
                .collect::<Vec<_>>(),
            vec![MinecraftTextureType::Cape, MinecraftTextureType::Skin]
        );
        assert_eq!(by_profile[0].texture.hash, "ab07");
    }
}
