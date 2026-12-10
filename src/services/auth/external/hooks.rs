//! Yggdrasil's part of Forge's external sign-in ([`ExternalHooks`]), on the same hooks as its
//! account flows: the provider row, locked and read again under the sign-in's transaction.

use aster_forge_auth::AuthTxn;
use aster_forge_auth::external::sign_in::{ExternalHooks, ProviderLock, ProviderPolicy};
use aster_forge_auth::external::store::ProviderId;
use aster_forge_auth::stage::{Holder, Provider};

use crate::db::repository::external_auth_provider_repo;
use crate::errors::Result;
use crate::services::user::account_hooks::YggdrasilAccountHooks;

use super::provider_config::provider_policy;

impl ExternalHooks for YggdrasilAccountHooks {
    // Not an `async fn`: the future holds only the transaction, not the witness, whose holder
    // type is not known to be `Sync`.
    fn lock_provider_in<H: Holder>(
        &self,
        txn: &AuthTxn<'_, Provider, H>,
        provider: ProviderId,
        mode: ProviderLock,
    ) -> impl Future<Output = Result<Option<ProviderPolicy>>> + Send {
        let transaction = txn.transaction();
        let registration_open = self.registration_open();
        async move {
            external_auth_provider_repo::lock_by_id(&transaction, provider.get(), mode)
                .await?
                .map(|row| provider_policy(&row, registration_open))
                .transpose()
        }
    }
}
