use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::Account;
use aster_forge_validation::identity::login::LoginIdentifier;
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_protocol::YggdrasilUser;

use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::db::repository::minecraft_profile_repo;
use crate::errors::Result;
use crate::runtime::SharedRuntimeState;
use crate::runtime::accounts::USERNAME_POLICY;

/// What a launcher's `username` field signs in with.
pub(super) struct LoginTarget {
    /// The identifier the password is verified for: the submitted one, or the username of the
    /// account a profile name stands for.
    pub(super) identifier: String,
    /// The profile a profile-name sign-in selects.
    pub(super) forced_profile: Option<minecraft_profile::Model>,
}

/// Resolves a launcher's `username` field. An account's username or address signs in as it is.
/// Otherwise, while profile-name sign-in is on, a Minecraft profile's name (ignoring letter case,
/// as player names compare) stands for its owner: the password is verified for the owner's
/// username (through Forge's verifier, with the owner's backoff bucket) and the profile is
/// selected. Anything else is verified as submitted, so an unknown name costs what an unknown
/// account costs.
///
/// Profile names are public (the profile lookup serves them), so resolving one before the
/// verifier reveals nothing a client could not read.
///
/// # Errors
///
/// The store's or the repository's database error.
pub(super) async fn resolve_login_target<S: SharedRuntimeState>(
    state: &S,
    submitted: &str,
    policy: &RuntimeYggdrasilPolicy,
) -> Result<LoginTarget> {
    let as_submitted = || LoginTarget {
        identifier: submitted.to_owned(),
        forced_profile: None,
    };
    let accounts = state.accounts().accounts();
    if let Ok(identifier) = LoginIdentifier::parse(submitted, &USERNAME_POLICY)
        && accounts
            .find_login_in(state.writer_db(), &identifier)
            .await?
            .is_some()
    {
        return Ok(as_submitted());
    }
    if !policy.allow_profile_name_login {
        return Ok(as_submitted());
    }
    let Some(profile) = minecraft_profile_repo::find_by_name(
        state.writer_db(),
        submitted,
        policy.profile_name_policy.allows_non_ascii(),
    )
    .await?
    else {
        return Ok(as_submitted());
    };
    let Some(owner) = accounts
        .find_in(state.writer_db(), AccountId::new(profile.user_id))
        .await?
    else {
        return Ok(as_submitted());
    };
    tracing::debug!(
        user_id = owner.id().get(),
        profile_id = profile.id,
        "yggdrasil login target resolved by profile name"
    );
    Ok(LoginTarget {
        identifier: owner.username().to_owned(),
        forced_profile: Some(profile),
    })
}

/// The protocol's user object: the account's public id as an unhyphenated UUID, never the
/// internal id.
pub(super) fn user_info(account: &Account) -> YggdrasilUser {
    YggdrasilUser {
        id: account.public_id().get().simple().to_string(),
        properties: Vec::new(),
    }
}
