use crate::config::{RuntimeConfig, site_url};
use crate::runtime::RuntimeConfigRuntimeState;
use crate::services::yggdrasil::signature;
use aster_yggdrasil_protocol::{YggdrasilMeta, YggdrasilMetaLinks, YggdrasilMetaResp};

/// The fixed `meta.implementationVersion` authlib-injector metadata advertises. It identifies
/// the implementation, not the deployment: it never follows the crate version, so unauthenticated
/// callers cannot fingerprint the running release.
pub const IMPLEMENTATION_VERSION: &str = "1.0.0";

/// Builds the authlib-injector server metadata response (`GET /`): server
/// name, implementation info, feature flags, skin domains, and the signature
/// public key used to verify signed texture responses.
pub fn metadata<S: RuntimeConfigRuntimeState>(state: &S) -> YggdrasilMetaResp {
    let runtime_config = state.runtime_config();
    let policy = runtime_config.yggdrasil();
    let signature_publickey = signature::signature_public_key(&policy).to_owned();
    YggdrasilMetaResp {
        meta: YggdrasilMeta {
            server_name: policy.server_name.clone(),
            implementation_name: policy.implementation_name.clone(),
            implementation_version: IMPLEMENTATION_VERSION.to_string(),
            links: meta_links(runtime_config),
            feature_non_email_login: policy.allow_profile_name_login,
            feature_enable_profile_key: policy.enable_profile_key,
            feature_enable_mojang_anti_features: policy.enable_mojang_anti_features,
            // TODO(profile-name-policy): drive this from the effective profile
            // name rule when custom profile name validation is supported.
            feature_username_check: true,
        },
        skin_domains: policy.skin_domains.clone(),
        signature_publickey,
    }
}

fn meta_links(runtime_config: &RuntimeConfig) -> Option<YggdrasilMetaLinks> {
    let public_site_url = site_url::public_site_url(runtime_config)?;
    let auth_policy = runtime_config.auth();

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
    use crate::config::auth_runtime::AUTH_ALLOW_USER_REGISTRATION;
    use crate::config::site_url::PUBLIC_SITE_URL;
    use crate::config::test_support::entry;

    #[test]
    fn register_link_points_into_the_app_and_homepage_at_the_landing_page() {
        let runtime_config = RuntimeConfig::load_at_startup(vec![
            entry(PUBLIC_SITE_URL.key(), r#"["https://skin.example.com"]"#),
            entry(AUTH_ALLOW_USER_REGISTRATION.key(), "true"),
        ])
        .expect("the test settings should load");

        let links = meta_links(&runtime_config).expect("site url configured");
        assert_eq!(links.homepage, "https://skin.example.com/");
        assert_eq!(
            links.register.as_deref(),
            Some("https://skin.example.com/app/register")
        );
    }
}
