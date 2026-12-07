use crate::config::{RuntimeConfig, auth_runtime, site_url, yggdrasil::RuntimeYggdrasilPolicy};
use crate::runtime::RuntimeConfigRuntimeState;
use crate::services::yggdrasil::signature;
use aster_yggdrasil_protocol::{YggdrasilMeta, YggdrasilMetaLinks, YggdrasilMetaResp};

/// Builds the authlib-injector server metadata response (`GET /`): server
/// name, implementation info, feature flags, skin domains, and the signature
/// public key used to verify signed texture responses.
pub fn metadata<S: RuntimeConfigRuntimeState>(state: &S) -> YggdrasilMetaResp {
    let runtime_config = state.runtime_config();
    let policy = RuntimeYggdrasilPolicy::from_runtime_config(runtime_config);
    let signature_publickey = runtime_config
        .auth_runtimes()
        .and_then(|runtimes| {
            signature::signature_public_key(&policy, runtimes.signature_key_sealer())
        })
        .unwrap_or_else(|error| {
        tracing::warn!(
            error = %error,
            "failed to resolve yggdrasil signature public key; using configured public key fallback"
        );
        policy.signature_public_key.clone()
    });
    YggdrasilMetaResp {
        meta: YggdrasilMeta {
            server_name: policy.server_name,
            implementation_name: "AsterYggdrasil".to_string(),
            implementation_version: env!("CARGO_PKG_VERSION").to_string(),
            links: meta_links(runtime_config),
            feature_non_email_login: policy.allow_profile_name_login,
            feature_enable_profile_key: policy.enable_profile_key,
            feature_enable_mojang_anti_features: policy.enable_mojang_anti_features,
            // TODO(profile-name-policy): drive this from the effective profile
            // name rule when custom profile name validation is supported.
            feature_username_check: true,
        },
        skin_domains: policy.skin_domains,
        signature_publickey,
    }
}

fn meta_links(runtime_config: &RuntimeConfig) -> Option<YggdrasilMetaLinks> {
    let public_site_url = site_url::public_site_url(runtime_config)?;
    let auth_policy = auth_runtime::RuntimeAuthPolicy::from_runtime_config(runtime_config);

    Some(YggdrasilMetaLinks {
        homepage: site_url::join_origin_and_path(&public_site_url, "/"),
        register: auth_policy.allow_user_registration.then(|| {
            site_url::join_origin_and_path(
                &public_site_url,
                &crate::config::frontend::app_path("/register"),
            )
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::meta_links;
    use crate::config::RuntimeConfig;
    use crate::config::site_url::PUBLIC_SITE_URL_KEY;
    use aster_forge_config::SystemConfigEntry;
    use aster_forge_utils::time::{Clock, SystemClock};

    fn config_model(key: &str, value: &str) -> SystemConfigEntry {
        SystemConfigEntry {
            id: 1,
            key: key.to_string(),
            value: value.to_string(),
            value_type: aster_forge_config::ConfigValueType::String,
            requires_restart: false,
            is_sensitive: false,
            source: aster_forge_config::ConfigSource::System,
            visibility: aster_forge_config::ConfigVisibility::Private,
            namespace: String::new(),
            category: crate::config::definitions::CONFIG_CATEGORY_SITE_PUBLIC.to_string(),
            description: "test".to_string(),
            updated_at: SystemClock.now(),
            updated_by: None,
        }
    }

    #[test]
    fn register_link_points_into_the_app_and_homepage_at_the_landing_page() {
        let runtime_config = RuntimeConfig::new();
        runtime_config.apply(config_model(
            PUBLIC_SITE_URL_KEY,
            r#"["https://skin.example.com"]"#,
        ));
        runtime_config.apply(config_model(
            crate::config::definitions::AUTH_ALLOW_USER_REGISTRATION_KEY,
            "true",
        ));

        let links = meta_links(&runtime_config).expect("site url configured");
        assert_eq!(links.homepage, "https://skin.example.com/");
        assert_eq!(
            links.register.as_deref(),
            Some("https://skin.example.com/app/register")
        );
    }
}
