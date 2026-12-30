//! Cross-flow query and normalization helpers shared by library, report, and
//! wardrobe moderation flows.

use crate::db::repository::wardrobe_item_repo;

use crate::db::repository::{
    minecraft_texture_repo, minecraft_texture_report_repo, minecraft_texture_tag_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{AccountRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState};
use aster_forge_api::NullablePatch;
use aster_forge_auth::accounts::Account;
use aster_yggdrasil_model::entities::minecraft_texture_report;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureReportStatus;
use std::collections::BTreeSet;

use crate::services::texture::*;

pub(in crate::services::texture) async fn admin_wardrobe_texture<S>(
    state: &S,
    texture_id: i64,
) -> Result<minecraft_texture_repo::TextureAsset>
where
    S: DatabaseRuntimeState,
{
    if texture_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
            "invalid texture library texture id",
        ));
    }
    let texture = minecraft_texture_repo::find_by_id(state.reader_db(), texture_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                format!("texture library texture '{texture_id}'"),
            )
        })?;
    if wardrobe_item_repo::find_by_texture(state.reader_db(), texture.id)
        .await?
        .is_none()
    {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
            format!("texture library texture '{texture_id}'"),
        ));
    }
    Ok(texture)
}

pub(in crate::services::texture) async fn admin_texture_report<S>(
    state: &S,
    report_id: i64,
) -> Result<minecraft_texture_report::Model>
where
    S: DatabaseRuntimeState,
{
    if report_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureReportNotFound,
            "invalid texture report id",
        ));
    }
    minecraft_texture_report_repo::find_by_id(state.reader_db(), report_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureReportNotFound,
                format!("texture report '{report_id}'"),
            )
        })
}

/// Asks the report state machine whether `event` applies to a report in
/// `status`, returning the transition or the API refusal it maps to.
pub(in crate::services::texture) fn require_report_transition(
    status: MinecraftTextureReportStatus,
    event: ReportEvent,
) -> Result<ReportTransition> {
    match report_state::next(ReportState::from_status(status), event) {
        ReportDecision::Next(transition) => Ok(transition),
        ReportDecision::Refused(ReportRefusal::NotPending) => {
            Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TextureReportNotPending,
                "only pending texture reports can be handled",
            ))
        }
        ReportDecision::Refused(ReportRefusal::Exists) => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureReportPendingExists,
            "a pending report already exists for this texture",
        )),
    }
}

pub(in crate::services::texture) async fn pending_admin_texture_report<S>(
    state: &S,
    report_id: i64,
    event: ReportEvent,
) -> Result<minecraft_texture_report::Model>
where
    S: DatabaseRuntimeState,
{
    let report = admin_texture_report(state, report_id).await?;
    require_report_transition(report.status, event)?;
    Ok(report)
}

/// Replaces the library tags of a texture on the given connection so the
/// write can join the caller's review transaction: a failed tag write then
/// rolls the review back instead of landing after a committed decision.
pub(in crate::services::texture) async fn replace_library_texture_tags_on<
    C: sea_orm::ConnectionTrait,
>(
    db: &C,
    texture_id: i64,
    tag_ids: &[i64],
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let unique_tag_ids = normalize_texture_tag_ids(tag_ids)?;
    let tags = minecraft_texture_tag_repo::find_by_ids(db, &unique_tag_ids).await?;
    if tags.len() != unique_tag_ids.len() {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
            "one or more texture library tags were not found",
        ));
    }
    minecraft_texture_tag_repo::replace_texture_tags(db, texture_id, &unique_tag_ids, now).await
}

pub(in crate::services::texture) async fn texture_report_info<S>(
    state: &S,
    report: &minecraft_texture_report::Model,
    url_audience: TextureImageUrlAudience,
) -> Result<TextureReportInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    let infos =
        texture_report_infos_by_reports(state, std::slice::from_ref(report), url_audience).await?;
    infos.into_iter().next().ok_or_else(|| {
        AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureReportNotFound,
            format!("texture report '{}'", report.id),
        )
    })
}

pub(in crate::services::texture) async fn texture_report_infos_by_reports<S>(
    state: &S,
    reports: &[minecraft_texture_report::Model],
    url_audience: TextureImageUrlAudience,
) -> Result<Vec<TextureReportInfo>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    use std::collections::HashMap;

    if reports.is_empty() {
        return Ok(Vec::new());
    }

    let texture_ids = reports
        .iter()
        .map(|report| report.texture_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut user_ids = BTreeSet::new();
    for report in reports {
        user_ids.insert(report.reporter_user_id);
        user_ids.insert(report.texture_owner_user_id);
        if let Some(handler_user_id) = report.handled_by_user_id {
            user_ids.insert(handler_user_id);
        }
    }
    let textures = minecraft_texture_repo::find_by_ids(state.reader_db(), &texture_ids).await?;
    let account_ids = user_ids
        .into_iter()
        .map(aster_forge_auth::AccountId::new)
        .collect::<Vec<_>>();
    let users = state
        .accounts()
        .accounts()
        .find_many_in(state.reader_db(), &account_ids)
        .await?
        .items;

    let textures_by_id = textures
        .into_iter()
        .map(|texture| (texture.id, texture))
        .collect::<HashMap<_, _>>();
    let users_by_id = users
        .into_iter()
        .map(|user| (user.id().get(), user))
        .collect::<HashMap<_, _>>();

    let existing_textures = reports
        .iter()
        .filter_map(|report| textures_by_id.get(&report.texture_id).cloned())
        .collect::<Vec<_>>();
    // The admin report view renders snapshots in every review state through
    // the site-scoped image endpoints; the reporter's own create response
    // keeps the public site pair (the reported texture was Published when
    // the report was filed) and self-service uploader avatars.
    let texture_metadata = match url_audience {
        TextureImageUrlAudience::PublicLibrary => {
            latest_round_texture_library_metadata_by_texture_ids(
                state,
                &existing_textures,
                None,
                TextureImageUrlAudience::PublicLibrary,
            )
            .await?
        }
        TextureImageUrlAudience::Admin => {
            latest_round_texture_library_metadata_by_texture_ids(
                state,
                &existing_textures,
                Some(crate::services::user::profile::AvatarAudience::AdminUser),
                TextureImageUrlAudience::Admin,
            )
            .await?
        }
    };
    let texture_metadata_by_id = texture_metadata
        .into_iter()
        .map(|texture| (texture.id, texture))
        .collect::<HashMap<_, _>>();

    Ok(reports
        .iter()
        .map(|report| TextureReportInfo {
            id: report.id,
            texture_id: report.texture_id,
            round_id: report.round_id,
            reason: report.reason,
            message: report.message.clone(),
            status: report.status,
            admin_note: report.admin_note.clone(),
            texture: texture_metadata_by_id.get(&report.texture_id).cloned(),
            texture_snapshot: TextureEvidenceSnapshot {
                texture_id: report.texture_id,
                owner_user_id: report.texture_owner_user_id,
                owner: users_by_id
                    .get(&report.texture_owner_user_id)
                    .map(texture_report_user_info),
                hash: report.texture_hash.clone(),
                texture_type: report.texture_type,
                texture_model: report.texture_model,
                display_name: report.texture_display_name.clone(),
                image_url: matches!(url_audience, TextureImageUrlAudience::Admin)
                    .then(|| format!("/api/v1/admin/textures/{}/image", report.texture_id)),
            },
            reporter: users_by_id
                .get(&report.reporter_user_id)
                .map(texture_report_user_info),
            handler: report
                .handled_by_user_id
                .and_then(|user_id| users_by_id.get(&user_id))
                .map(texture_report_user_info),
            handled_at: report.handled_at,
            created_at: report.created_at,
            updated_at: report.updated_at,
        })
        .collect())
}

fn texture_report_user_info(user: &Account) -> TextureReportUserInfo {
    TextureReportUserInfo {
        public_uuid: user.public_id().get().simple().to_string(),
        name: user.username().to_owned(),
    }
}

pub(in crate::services::texture) fn ensure_texture_library_enabled<S>(state: &S) -> Result<()>
where
    S: RuntimeConfigRuntimeState,
{
    let policy = state.runtime_config().texture_library();
    if !policy.enabled {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryDisabled,
            "public texture library is disabled",
        ));
    }
    Ok(())
}

pub(in crate::services::texture) fn normalize_review_note_optional(
    value: Option<String>,
) -> Result<Option<String>> {
    match value {
        Some(value) => normalize_review_note(&value),
        None => Ok(None),
    }
}

pub(in crate::services::texture) fn normalize_review_note_required(
    value: Option<String>,
) -> Result<String> {
    normalize_review_note_optional(value)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryReviewNoteInvalid,
                "review note is required when rejecting a texture library submission",
            )
        })
}

fn normalize_review_note(value: &str) -> Result<Option<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > 512 {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryReviewNoteInvalid,
            "review note must not exceed 512 characters",
        ));
    }
    Ok(Some(value.to_string()))
}

pub(in crate::services::texture) fn normalize_report_message(
    value: Option<String>,
) -> Result<Option<String>> {
    match value {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                return Ok(None);
            }
            if value.chars().count() > 1000 {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureReportMessageInvalid,
                    "report message must not exceed 1000 characters",
                ));
            }
            Ok(Some(value.to_string()))
        }
        None => Ok(None),
    }
}

pub(in crate::services::texture) fn normalize_admin_report_note(
    value: Option<String>,
) -> Result<Option<String>> {
    match value {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                return Ok(None);
            }
            if value.chars().count() > 512 {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureReportMessageInvalid,
                    "admin note must not exceed 512 characters",
                ));
            }
            Ok(Some(value.to_string()))
        }
        None => Ok(None),
    }
}

pub(in crate::services::texture) fn normalize_texture_display_name_patch(
    value: NullablePatch<String>,
) -> Result<Option<String>> {
    match value {
        NullablePatch::Absent => Ok(None),
        NullablePatch::Null => Ok(None),
        NullablePatch::Value(value) => normalize_texture_display_name(&value),
    }
}

/// Normalizes a wardrobe display name: trims whitespace, maps blank values
/// to `None`, and enforces the 96-character limit.
pub fn normalize_texture_display_name(value: &str) -> Result<Option<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > 96 {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNameInvalid,
            "texture display name must not exceed 96 characters",
        ));
    }
    Ok(Some(value.to_string()))
}

pub(in crate::services::texture) fn normalize_texture_tag_ids(tag_ids: &[i64]) -> Result<Vec<i64>> {
    let mut unique = BTreeSet::new();
    for tag_id in tag_ids {
        if *tag_id <= 0 {
            return Err(AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
                "invalid texture library tag id",
            ));
        }
        unique.insert(*tag_id);
    }
    Ok(unique.into_iter().collect())
}

pub(in crate::services::texture) fn normalize_texture_tag_name(
    value: &str,
) -> Result<(String, String)> {
    let name = value.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNameInvalid,
            "texture library tag name must be 1-64 characters",
        ));
    }
    Ok((name.to_string(), name.to_lowercase()))
}

pub(in crate::services::texture) fn normalize_texture_tag_color(value: &str) -> Result<String> {
    let color = value.trim();
    let valid = color.len() == 7
        && color
            .strip_prefix('#')
            .is_some_and(|digits| digits.chars().all(|ch| ch.is_ascii_hexdigit()));
    if !valid {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagColorInvalid,
            "texture library tag color must be a #RRGGBB value",
        ));
    }
    Ok(color.to_ascii_lowercase())
}
