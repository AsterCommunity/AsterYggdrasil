#![expect(
    dead_code,
    unused_imports,
    reason = "Mock-server helpers and re-exports are exercised only by the test binaries covering their provider kind."
)]

pub mod flow;
pub mod oauth2;
pub mod oidc;

use aster_yggdrasil::db::repository::external_auth_provider_repo;
use aster_yggdrasil::entities::external_auth_provider;
use aster_yggdrasil::runtime::SharedRuntimeState;
use sea_orm::{ActiveValue::Set, IntoActiveModel};

use crate::common;

/// Inserts the provider `model` and, when given, seals `client_secret` for it with the test
/// master key, as the admin API does (insert, then seal with the row's id).
pub async fn insert_provider(
    state: &aster_yggdrasil::runtime::AppState,
    model: external_auth_provider::ActiveModel,
    client_secret: Option<&str>,
) -> external_auth_provider::Model {
    let provider = external_auth_provider_repo::create(state.writer_db(), model)
        .await
        .expect("the test provider should insert");
    let Some(secret) = client_secret else {
        return provider;
    };
    let sealed = common::secret_keys()
        .seal(
            &aster_yggdrasil_migration::secrets::SealedSecretSubject::ProviderClientSecret {
                provider_id: provider.id,
            },
            secret,
        )
        .expect("the test client secret should seal");
    let mut active = provider.into_active_model();
    active.sealed_client_secret = Set(Some(sealed));
    external_auth_provider_repo::update(state.writer_db(), active)
        .await
        .expect("the test provider's secret should store")
}
