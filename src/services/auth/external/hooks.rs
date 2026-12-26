//! Yggdrasil's part of Forge's external sign-in ([`ExternalHooks`]), on the same hooks as its
//! account flows: the provider row, locked and read again under the sign-in's transaction, and
//! deleted before Forge deletes the provider's identities.

use aster_forge_auth::external::sign_in::{ExternalHooks, ProviderPolicy};
use aster_forge_auth::external::store::ProviderId;
use aster_forge_db::transaction::TransactionRef;

use crate::db::repository::external_auth_provider_repo;
use crate::errors::Result;
use crate::services::user::account_hooks::YggdrasilAccountHooks;

use super::provider_config::provider_policy;

impl ExternalHooks for YggdrasilAccountHooks {
    async fn lock_provider_in(
        &self,
        txn: TransactionRef<'_>,
        provider: ProviderId,
    ) -> Result<Option<ProviderPolicy>> {
        external_auth_provider_repo::lock_by_id(&txn, provider.get())
            .await?
            .map(|row| {
                provider_policy(&row, self.registration_open(), self.mail_delivery())
                    .map(|policy| policy.provider)
            })
            .transpose()
    }

    async fn delete_provider_row_in(
        &self,
        txn: TransactionRef<'_>,
        provider: ProviderId,
    ) -> Result<bool> {
        external_auth_provider_repo::delete(&txn, provider.get()).await
    }
}
