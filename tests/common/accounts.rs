//! Accounts made and read directly through Forge's account store, for tests that need an account
//! without driving the registration routes.

use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::{Created, NewAccount, NewStanding};
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::identity::login::LoginIdentifier;
use aster_yggdrasil::db::repository::account_profile_repo::{self, NewAccountProfile};
use aster_yggdrasil::runtime::accounts::USERNAME_POLICY;
use aster_yggdrasil::runtime::{AccountRuntimeState as _, AppState};
use aster_yggdrasil::services::user::account::AccountUser;
use aster_yggdrasil_model::types::user::UserRole;

/// The password of every account [`create_account`] makes.
pub const TEST_ACCOUNT_PASSWORD: &str = "test-account-password-1";

/// An active account with its profile row, as an administrator creates one (the address assumed,
/// no password change due), its password [`TEST_ACCOUNT_PASSWORD`]. `username` follows
/// Yggdrasil's username policy (4 to 16 ASCII letters, digits, `-` and `_`).
pub async fn create_account(
    state: &AppState,
    username: &str,
    email: &str,
    role: UserRole,
) -> AccountUser {
    let username = USERNAME_POLICY
        .parse(username)
        .expect("a test username follows the username policy");
    let email = NormalizedEmail::parse(email).expect("a test address parses");
    let password = state
        .accounts()
        .hasher()
        .hash_password(TEST_ACCOUNT_PASSWORD)
        .await
        .expect("the test password should hash");
    let accounts = state.accounts().accounts();
    let id = aster_forge_db::transaction::with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> aster_yggdrasil::errors::Result<i64> {
            let new = NewAccount {
                username: &username,
                email: &email,
                password: &password,
                standing: NewStanding::Assumed,
                must_change_password: false,
            };
            let Created::Held(created) = accounts.create(auth, new).await? else {
                panic!("the test account's username and address are free");
            };
            let id = created.account().id().get();
            account_profile_repo::create(
                &created.auth().transaction(),
                NewAccountProfile {
                    id,
                    role,
                    display_name: None,
                    now: created.locked_at(),
                },
            )
            .await?;
            Ok(id)
        },
    )
    .await
    .expect("the test account should be created");
    account_by_id(state, id)
        .await
        .expect("the test account exists")
}

/// Account `id` with its profile row, read from the writer; `None` when it does not exist.
pub async fn account_by_id(state: &AppState, id: i64) -> Option<AccountUser> {
    AccountUser::find(
        state.writer_db(),
        state.accounts().accounts(),
        aster_forge_auth::AccountId::new(id),
    )
    .await
    .expect("the test account should read")
}

/// The account `identifier` (a username or an address) names, if it may sign in: Forge's
/// sign-in lookup, which leaves out accounts awaiting activation and disabled ones.
pub async fn account_by_identifier(state: &AppState, identifier: &str) -> Option<AccountUser> {
    let identifier =
        LoginIdentifier::parse(identifier, &USERNAME_POLICY).expect("a test identifier parses");
    let login = state
        .accounts()
        .accounts()
        .find_login_in(state.writer_db(), &identifier)
        .await
        .expect("the sign-in lookup should run")?;
    account_by_id(state, login.account().id().get()).await
}
