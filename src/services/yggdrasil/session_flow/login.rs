use crate::db::repository::{minecraft_profile_repo, user_repo};
use crate::runtime::DatabaseRuntimeState;
use crate::services::auth::credentials::find_local_account;
use aster_forge_auth::CredentialAccount;
use aster_forge_validation::login::LoginIdentifier;
use aster_yggdrasil_model::entities::{minecraft_profile, user};
use aster_yggdrasil_protocol::YggdrasilUser;

/// The account a Yggdrasil identifier names, as the credential verifier sees
/// it: the user, the profile a profile-name login forces, and the stored
/// login value the lookup matched.
pub(super) struct LoginTarget {
    pub(super) user: user::Model,
    pub(super) forced_profile: Option<minecraft_profile::Model>,
    login_key: String,
}

impl CredentialAccount for LoginTarget {
    fn login_key(&self) -> &str {
        &self.login_key
    }

    fn password_hash(&self) -> Option<&str> {
        Some(&self.user.password_hash)
    }
}

/// Finds the account `identifier` names: a local username or confirmed email
/// first, then, when profile-name login is allowed and the identifier is a
/// username, the Minecraft profile named `submitted` (the name as sent;
/// profile names are case-preserving). A profile's login key is its stored
/// name ASCII-lowercased, the canonical form of a username-shaped
/// identifier, so a collation matching other spellings never matches here.
pub(super) async fn find_login_target<S: DatabaseRuntimeState>(
    state: &S,
    identifier: &LoginIdentifier,
    submitted: &str,
    allow_profile_name_login: bool,
) -> crate::errors::Result<Option<LoginTarget>> {
    tracing::debug!(
        identifier_has_at = matches!(identifier, LoginIdentifier::Email(_)),
        allow_profile_name_login,
        "resolving yggdrasil login target"
    );
    if let Some(account) = find_local_account(state.writer_db(), identifier).await? {
        tracing::debug!(
            user_id = account.user().id,
            "yggdrasil login target resolved by local user identifier"
        );
        let login_key = account.login_key().to_owned();
        return Ok(Some(LoginTarget {
            user: account.into_user(),
            forced_profile: None,
            login_key,
        }));
    }
    if !allow_profile_name_login || !matches!(identifier, LoginIdentifier::Username(_)) {
        return Ok(None);
    }
    let Some(profile) =
        minecraft_profile_repo::find_by_name(state.writer_db(), submitted.trim()).await?
    else {
        tracing::debug!("yggdrasil login target not found by profile name");
        return Ok(None);
    };
    let user = user_repo::find_by_id(state.writer_db(), profile.user_id).await?;
    tracing::debug!(
        user_id = user.id,
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        "yggdrasil login target resolved by profile name"
    );
    Ok(Some(LoginTarget {
        user,
        login_key: profile.name.to_ascii_lowercase(),
        forced_profile: Some(profile),
    }))
}

pub(super) fn user_info(user: &user::Model) -> YggdrasilUser {
    YggdrasilUser {
        // authlib-injector serializes User ID as an unhyphenated UUID. Keep
        // the internal auto-increment database id out of the protocol surface.
        id: user.public_uuid.clone(),
        properties: Vec::new(),
    }
}
