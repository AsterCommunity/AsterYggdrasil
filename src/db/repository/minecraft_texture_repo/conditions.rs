//! Shared query conditions for texture asset lookups and listings.

use aster_yggdrasil_model::entities::minecraft_texture;
use aster_yggdrasil_model::entities::texture_blob;
use aster_yggdrasil_model::entities::texture_library_round;
use aster_yggdrasil_model::entities::wardrobe_item;
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureBlobState, MinecraftTextureLibraryRoundStatus, MinecraftTextureLibraryStatus,
    MinecraftTextureModel, MinecraftTextureType,
};
use sea_orm::{ColumnTrait, Condition, ExprTrait};

/// "The texture is a wardrobe entry" filter: its id appears in
/// `wardrobe_items`.
pub(super) fn wardrobe_membership_condition() -> Condition {
    minecraft_texture::Column::Id
        .in_subquery(
            sea_orm::sea_query::Query::select()
                .column(wardrobe_item::Column::TextureId)
                .from(wardrobe_item::Entity)
                .to_owned(),
        )
        .into()
}

pub(crate) fn blob_hash_condition(hash: &str) -> Condition {
    minecraft_texture::Column::BlobId
        .in_subquery(active_blob_ids_for_hash(hash))
        .into()
}

/// Ids of the active blob generations holding `hash`.
pub(crate) fn active_blob_ids_for_hash(hash: &str) -> sea_orm::sea_query::SelectStatement {
    sea_orm::sea_query::Query::select()
        .column(texture_blob::Column::Id)
        .from(texture_blob::Entity)
        .and_where(texture_blob::Column::Hash.eq(hash))
        .and_where(texture_blob::Column::State.eq(MinecraftTextureBlobState::Active))
        .to_owned()
}

/// "The texture is publicly published in the library" filter.
pub(super) fn library_published_condition() -> Condition {
    minecraft_texture::Column::Id
        .in_subquery(
            sea_orm::sea_query::Query::select()
                .column(texture_library_round::Column::TextureId)
                .from(texture_library_round::Entity)
                .and_where(
                    texture_library_round::Column::Status
                        .eq(MinecraftTextureLibraryRoundStatus::Published),
                )
                .to_owned(),
        )
        .into()
}

/// "The texture's library entry has exactly this status" filter; `Private`
/// means the texture is not publicly listed: it either never joined the
/// library (no entry) or left it (a `Withdrawn` entry, which the metadata
/// projection also renders as `Private`).
pub(super) fn library_status_condition(status: MinecraftTextureLibraryStatus) -> Condition {
    use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus;
    let latest = sea_orm::sea_query::Query::select()
        .expr(sea_orm::sea_query::Expr::col(texture_library_round::Column::Id).max())
        .from(texture_library_round::Entity)
        .group_by_col(texture_library_round::Column::TextureId)
        .to_owned();
    let mut matching = sea_orm::sea_query::Query::select();
    matching
        .column(texture_library_round::Column::TextureId)
        .from(texture_library_round::Entity)
        .and_where(texture_library_round::Column::Id.in_subquery(latest));
    if status == MinecraftTextureLibraryStatus::Private {
        matching.and_where(
            texture_library_round::Column::Status.ne(MinecraftTextureLibraryRoundStatus::Withdrawn),
        );
        return minecraft_texture::Column::Id
            .not_in_subquery(matching.to_owned())
            .into();
    }
    matching.and_where(texture_library_round::Column::Status.eq(status.as_str()));
    minecraft_texture::Column::Id
        .in_subquery(matching.to_owned())
        .into()
}

pub(super) fn texture_keyword_condition(keyword: &str) -> Condition {
    let normalized = keyword.to_ascii_lowercase();
    let mut condition = Condition::any()
        .add(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .cond_where(
                        Condition::any()
                            .add(texture_blob::Column::Hash.contains(keyword))
                            .add(texture_blob::Column::MimeType.contains(keyword)),
                    )
                    .to_owned(),
            ),
        )
        .add(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .and_where(wardrobe_item::Column::DisplayName.contains(keyword))
                    .to_owned(),
            ),
        );

    if normalized == MinecraftTextureType::Skin.as_str() {
        condition =
            condition.add(minecraft_texture::Column::TextureType.eq(MinecraftTextureType::Skin));
    }
    if normalized == MinecraftTextureType::Cape.as_str() {
        condition =
            condition.add(minecraft_texture::Column::TextureType.eq(MinecraftTextureType::Cape));
    }
    if normalized == MinecraftTextureModel::Default.as_str() {
        condition = condition
            .add(minecraft_texture::Column::TextureModel.eq(MinecraftTextureModel::Default));
    }
    if normalized == MinecraftTextureModel::Slim.as_str() {
        condition =
            condition.add(minecraft_texture::Column::TextureModel.eq(MinecraftTextureModel::Slim));
    }

    condition
}
