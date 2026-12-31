use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::runtime::{CacheRuntimeState, RuntimeConfigRuntimeState};
use aster_forge_cache::{CacheExt, CacheGroup, FillOutcome, GroupFill, GroupLookup};
use aster_forge_validation::name_key::FoldedName;
use aster_yggdrasil_model::entities::{minecraft_profile, yggdrasil_session_forward_server};
use aster_yggdrasil_protocol::{YggdrasilProfile, YggdrasilProfileProperty};
use serde::{Deserialize, Serialize};

const JOIN_SESSION_TTL_SECS: u64 = 30;
const JOIN_SESSION_PREFIX: &str = "yggdrasil:join:";
const PROFILE_NAME_SUMMARY_TTL_SECS: u64 = 300;
const PROFILE_NAME_SUMMARY_PREFIX: &str = "yggdrasil:profile-name-summary:";
const PROFILE_PROPERTIES_TTL_SECS: u64 = 300;
/// The group of every profile's signed and unsigned properties; one child per profile id.
const PROFILE_PROPERTIES_GROUP: &str = "com.astercosm.yggdrasil.profile-properties";
const SESSION_FORWARD_SERVER_TTL_SECS: u64 = 60;
const SESSION_FORWARD_SERVER_KEY: &str = "yggdrasil:session-forward:enabled:v1";

/// A launcher's `join`, for the server's `hasJoined` within [`JOIN_SESSION_TTL_SECS`]. A record
/// of an earlier layout (without `session_id`) does not decode and reads as a miss; records live
/// 30 seconds, so none outlasts an upgrade for long.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct YggdrasilJoinSession {
    /// The `sid` of the launcher session that joined: `hasJoined` checks it is still live.
    pub(super) session_id: String,
    pub(super) profile_id: i64,
    pub(super) profile_uuid: String,
    pub(super) profile_name: String,
    pub(super) server_id: String,
    pub(super) ip_address: Option<String>,
}

pub(super) async fn set_join_session<S>(state: &S, server_id: &str, session: &YggdrasilJoinSession)
where
    S: CacheRuntimeState,
{
    state
        .cache()
        .set(
            &join_session_key(server_id),
            session,
            Some(JOIN_SESSION_TTL_SECS),
        )
        .await;
}

pub(super) async fn get_join_session<S>(state: &S, server_id: &str) -> Option<YggdrasilJoinSession>
where
    S: CacheRuntimeState,
{
    state.cache().get(&join_session_key(server_id)).await
}

pub(super) async fn get_profile_name_summary<S>(state: &S, name: &str) -> Option<YggdrasilProfile>
where
    S: CacheRuntimeState,
{
    state.cache().get(&profile_name_summary_key(name)).await
}

pub(super) async fn set_profile_name_summary<S>(state: &S, profile: &YggdrasilProfile)
where
    S: CacheRuntimeState,
{
    state
        .cache()
        .set(
            &profile_name_summary_key(&profile.name),
            profile,
            Some(PROFILE_NAME_SUMMARY_TTL_SECS),
        )
        .await;
}

pub(super) async fn invalidate_profile_name_summary<S>(state: &S, name: &str)
where
    S: CacheRuntimeState,
{
    state.cache().delete(&profile_name_summary_key(name)).await;
}

/// Reads a profile's cached properties; on a miss, the fill stores the properties loaded after
/// this lookup, unless the profile's group was invalidated in between.
pub(super) async fn lookup_profile_properties<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    signed: bool,
) -> GroupLookup<Vec<YggdrasilProfileProperty>>
where
    S: CacheRuntimeState + RuntimeConfigRuntimeState,
{
    state
        .cache()
        .lookup(
            &profile_properties_group(profile.id),
            &profile_properties_leaf(state, profile, signed),
        )
        .await
}

/// Stores properties loaded after [`lookup_profile_properties`] with its fill; a fill voided by an
/// invalidation stores nothing.
pub(super) async fn fill_profile_properties<S>(
    state: &S,
    fill: GroupFill,
    properties: &[YggdrasilProfileProperty],
) -> FillOutcome
where
    S: CacheRuntimeState,
{
    state
        .cache()
        .fill(fill, &properties, Some(PROFILE_PROPERTIES_TTL_SECS))
        .await
}

/// Invalidates every cached property set of profile `profile_id` (signed or not, any policy), and
/// voids the fills of lookups made before.
pub(crate) async fn invalidate_profile_properties<S>(state: &S, profile_id: i64)
where
    S: CacheRuntimeState,
{
    state
        .cache()
        .invalidate_group(&profile_properties_group(profile_id))
        .await;
}

pub(super) async fn get_enabled_session_forward_servers<S>(
    state: &S,
) -> Option<Vec<yggdrasil_session_forward_server::Model>>
where
    S: CacheRuntimeState,
{
    state.cache().get(SESSION_FORWARD_SERVER_KEY).await
}

pub(super) async fn set_enabled_session_forward_servers<S>(
    state: &S,
    servers: &[yggdrasil_session_forward_server::Model],
) where
    S: CacheRuntimeState,
{
    state
        .cache()
        .set(
            SESSION_FORWARD_SERVER_KEY,
            &servers,
            Some(SESSION_FORWARD_SERVER_TTL_SECS),
        )
        .await;
}

pub(super) async fn invalidate_session_forward_servers<S>(state: &S)
where
    S: CacheRuntimeState,
{
    state.cache().delete(SESSION_FORWARD_SERVER_KEY).await;
}

fn profile_name_summary_key(name: &str) -> String {
    let key = FoldedName::new(name).key();
    format!(
        "{PROFILE_NAME_SUMMARY_PREFIX}{}",
        hex::encode(key.as_bytes())
    )
}

fn profile_properties_group(profile_id: i64) -> CacheGroup {
    CacheGroup::new(PROFILE_PROPERTIES_GROUP).child(profile_id)
}

/// The entry within the profile's group: the profile's version, the signing choice and the
/// policy that shapes the properties (including its upload switches).
fn profile_properties_leaf<S>(state: &S, profile: &minecraft_profile::Model, signed: bool) -> String
where
    S: RuntimeConfigRuntimeState,
{
    let policy = state.runtime_config().yggdrasil();
    format!(
        "{}:{}:{}",
        profile.updated_at.timestamp_millis(),
        signed,
        yggdrasil_policy_fingerprint(&policy)
    )
}

fn yggdrasil_policy_fingerprint(policy: &RuntimeYggdrasilPolicy) -> String {
    #[derive(Serialize)]
    struct Fingerprint<'a> {
        allow_skin_upload: bool,
        allow_cape_upload: bool,
        public_base_urls: &'a [String],
        texture_public_base_url: &'a Option<String>,
        signature_public_key_hash: String,
        signature_private_key_hash: String,
    }

    let payload = serde_json::to_vec(&Fingerprint {
        allow_skin_upload: policy.allow_skin_upload,
        allow_cape_upload: policy.allow_cape_upload,
        public_base_urls: &policy.public_base_urls,
        texture_public_base_url: &policy.texture_public_base_url,
        signature_public_key_hash: aster_forge_crypto::sha256_hex(
            policy.signature_public_key.as_bytes(),
        ),
        // The sealed form: it changes whenever the key does.
        signature_private_key_hash: aster_forge_crypto::sha256_hex(
            policy.signature_private_key.to_string().as_bytes(),
        ),
    })
    .unwrap_or_else(|error| {
        tracing::warn!(
            error = %error,
            "failed to serialize yggdrasil cache policy fingerprint"
        );
        Vec::new()
    });
    aster_forge_crypto::sha256_hex(&payload)
}

fn join_session_key(server_id: &str) -> String {
    format!(
        "{JOIN_SESSION_PREFIX}{}",
        aster_forge_crypto::sha256_hex(server_id.as_bytes())
    )
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]
mod tests {
    use super::*;
    use aster_forge_cache::CacheBackend;
    use aster_forge_cache::CacheConfig;
    use aster_forge_cache::create_cache;
    use std::sync::Arc;

    struct CacheState {
        cache: Arc<dyn CacheBackend>,
    }

    impl crate::runtime::CacheRuntimeState for CacheState {
        fn cache(&self) -> &Arc<dyn CacheBackend> {
            &self.cache
        }
    }

    async fn cache_state() -> CacheState {
        CacheState {
            cache: create_cache(
                &CacheConfig::default(),
                aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
                aster_forge_cache::CacheMetrics::disabled(),
            )
            .await
            .expect("the test memory cache should build"),
        }
    }

    #[tokio::test]
    async fn profile_name_summary_cache_is_case_insensitive_for_ascii_names() {
        let state = cache_state().await;
        let profile = YggdrasilProfile {
            id: "0123456789abcdef0123456789abcdef".to_string(),
            name: "Steve".to_string(),
            properties: None,
        };

        set_profile_name_summary(&state, &profile).await;

        for name in ["Steve", "steve", "STEVE"] {
            let cached = get_profile_name_summary(&state, name)
                .await
                .expect("profile summary should be cached case-insensitively");
            assert_eq!(cached.id, profile.id);
            assert_eq!(cached.name, profile.name);
        }
        invalidate_profile_name_summary(&state, "sTeVe").await;
        assert!(get_profile_name_summary(&state, "Steve").await.is_none());
    }

    /// An invalidation drops every property set of the profile and voids a fill whose lookup came
    /// before it (a value loaded before the change is never stored after it); other profiles keep
    /// theirs.
    #[tokio::test]
    async fn profile_properties_invalidation_drops_the_profile_and_voids_earlier_fills() {
        let state = cache_state().await;
        let properties = vec![YggdrasilProfileProperty {
            name: "textures".to_string(),
            value: "value".to_string(),
            signature: None,
        }];
        let (seven, eight) = (profile_properties_group(7), profile_properties_group(8));
        for group in [&seven, &eight] {
            let lookup = state
                .cache
                .lookup::<Vec<YggdrasilProfileProperty>>(group, "leaf")
                .await;
            assert!(lookup.value.is_none());
            assert_eq!(
                fill_profile_properties(&state, lookup.fill, &properties).await,
                FillOutcome::Stored
            );
        }

        let before = state
            .cache
            .lookup::<Vec<YggdrasilProfileProperty>>(&seven, "other-leaf")
            .await;
        invalidate_profile_properties(&state, 7).await;

        assert_eq!(
            fill_profile_properties(&state, before.fill, &properties).await,
            FillOutcome::NotStored,
            "a fill from before the invalidation must store nothing"
        );
        let after = state
            .cache
            .lookup::<Vec<YggdrasilProfileProperty>>(&seven, "leaf")
            .await;
        assert!(after.value.is_none(), "profile 7's properties are gone");
        let other = state
            .cache
            .lookup::<Vec<YggdrasilProfileProperty>>(&eight, "leaf")
            .await;
        let other = other.value.expect("profile 8 keeps its properties");
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].value, "value");
    }

    #[tokio::test]
    async fn profile_name_summary_key_preserves_ascii_safe_distinctions() {
        assert_eq!(
            profile_name_summary_key("Steve_1"),
            profile_name_summary_key("steve_1")
        );
        assert_ne!(
            profile_name_summary_key("Steve_1"),
            profile_name_summary_key("Steve_2")
        );
        assert_eq!(
            profile_name_summary_key("Straße"),
            profile_name_summary_key("STRASSE")
        );
    }
}
