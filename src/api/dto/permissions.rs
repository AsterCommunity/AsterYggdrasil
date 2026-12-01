//! Permission registry API DTOs.

use aster_yggdrasil_model::types::locale::LocaleTag;
use serde::Deserialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::{IntoParams, ToSchema};

/// Query selecting the locale of the permission label bundle.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(IntoParams, ToSchema)
)]
pub struct PermissionLocalizationQuery {
    /// BCP 47 locale tag such as `zh-CN`; resolved exact match, then parent
    /// tag (`zh-CN` -> `zh`), then the default locale `en`. Omitted means the
    /// default locale. `Accept-Language` is never consulted.
    #[cfg_attr(
        all(debug_assertions, feature = "openapi"),
        param(value_type = Option<String>, example = "zh-CN")
    )]
    pub locale: Option<LocaleTag>,
}
