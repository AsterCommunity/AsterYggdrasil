//! Launcher sessions end with the account's: after a password change or reset, an administrator
//! ending every session or disabling the account, and the account's own "sign out other
//! sessions", the launcher's old token is refused by `validate`, `refresh`, `join` and a texture
//! upload. An account that must change its password first is told so.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use serde_json::{Value, json};

use super::{Answer, PASSWORD, admin_view, call, mailed_link, post, register, request};

const AUTHENTICATE: &str = "/api/yggdrasil/authserver/authenticate";
const VALIDATE: &str = "/api/yggdrasil/authserver/validate";
const REFRESH: &str = "/api/yggdrasil/authserver/refresh";
const JOIN: &str = "/api/yggdrasil/sessionserver/session/minecraft/join";
const NEW_PASSWORD: &str = "new-password-5678";

/// A player signed in to the site and to a launcher, with one Minecraft profile the launcher
/// session selected.
pub struct Player {
    pub id: i64,
    pub site: String,
    pub launcher: String,
    pub client: String,
    pub profile_id: String,
    pub profile_name: String,
    pub email: String,
}

/// Registers `name`, which signs in to the site, makes the profile `{name}mc` and signs in to a
/// launcher with it selected: one site session and one launcher session.
pub async fn player<S, B>(app: &S, admin: &str, name: &str) -> Player
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let email = format!("{name}@example.org");
    let registered = register(app, name, &email).await;
    assert_eq!(registered.status, 200, "{}", registered.body);
    let site = registered.access.expect("registering signs in to the site");
    let profile_name = format!("{}mc", name.replace(['_', '-'], ""));
    let profile = post(
        app,
        "/api/v1/me/minecraft-profiles",
        Some(&site),
        json!({ "name": profile_name }),
    )
    .await;
    assert_eq!(profile.status, 200, "{}", profile.body);
    let profile_id = profile.body["data"]["id"]
        .as_str()
        .expect("the profile id")
        .to_owned();
    let client = format!("{name}-client");
    let signed_in = authenticate(app, &email, PASSWORD, &client).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    assert_eq!(signed_in.body["selectedProfile"]["id"], profile_id.as_str());
    let launcher = signed_in.body["accessToken"]
        .as_str()
        .expect("the launcher's token")
        .to_owned();
    let id = admin_view(app, admin, name).await.expect("the account")["id"]
        .as_i64()
        .expect("the account id");
    Player {
        id,
        site,
        launcher,
        client,
        profile_id,
        profile_name,
        email,
    }
}

/// A launcher's `authenticate`.
pub async fn authenticate<S, B>(app: &S, username: &str, password: &str, client: &str) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    post(
        app,
        AUTHENTICATE,
        None,
        json!({
            "username": username,
            "password": password,
            "clientToken": client,
            "agent": { "name": "Minecraft", "version": 1 }
        }),
    )
    .await
}

/// The launcher's `join` of `server_id` with `token`.
pub async fn join<S, B>(app: &S, player: &Player, token: &str, server_id: &str) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    post(
        app,
        JOIN,
        None,
        json!({
            "accessToken": token,
            "selectedProfile": player.profile_id,
            "serverId": server_id
        }),
    )
    .await
}

/// The game server's `hasJoined` for the player and `server_id`.
pub async fn has_joined<S, B>(app: &S, player: &Player, server_id: &str) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        request(
            Method::GET,
            &format!(
                "/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username={}&serverId={server_id}",
                player.profile_name
            ),
            None,
        )
        .to_request(),
    )
    .await
}

/// `token` is refused everywhere a launcher uses it: `validate`, `refresh` and `join` with the
/// protocol's invalid token, a texture upload with 401.
pub async fn assert_launcher_token_ended<S, B>(app: &S, player: &Player, token: &str, change: &str)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let pair = json!({ "accessToken": token, "clientToken": player.client });
    for (uri, answer) in [
        (VALIDATE, post(app, VALIDATE, None, pair.clone()).await),
        (REFRESH, post(app, REFRESH, None, pair.clone()).await),
        (JOIN, join(app, player, token, "after-change").await),
    ] {
        assert_eq!(answer.status, 403, "{change}: {uri}: {}", answer.body);
        assert_eq!(
            answer.body["error"], "ForbiddenOperationException",
            "{change}: {uri}"
        );
    }
    let upload = call(
        app,
        request(
            Method::PUT,
            &format!("/api/yggdrasil/api/user/profile/{}/skin", player.profile_id),
            Some(token),
        )
        .insert_header(("Content-Type", "multipart/form-data; boundary=x"))
        .set_payload("--x--\r\n")
        .to_request(),
    )
    .await;
    assert_eq!(upload.status, 401, "{change}: upload: {}", upload.body);
}

/// The launcher token works before the change.
async fn assert_launcher_token_live<S, B>(app: &S, player: &Player)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let valid = post(
        app,
        VALIDATE,
        None,
        json!({ "accessToken": player.launcher, "clientToken": player.client }),
    )
    .await;
    assert_eq!(valid.status, 204, "{}", valid.body);
}

/// An administrator's request on the account.
async fn admin_send<S, B>(app: &S, admin: &str, method: Method, uri: &str, body: Value) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        request(method, uri, Some(admin))
            .set_json(body)
            .to_request(),
    )
    .await
}

#[actix_web::test]
async fn a_password_change_ends_the_launcher_session() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_change").await;
    assert_launcher_token_live(&app, &player).await;

    let changed = call(
        &app,
        request(Method::PUT, "/api/v1/auth/password", Some(&player.site))
            .set_json(json!({ "current_password": PASSWORD, "new_password": NEW_PASSWORD }))
            .to_request(),
    )
    .await;
    assert_eq!(changed.status, 200, "{}", changed.body);

    assert_launcher_token_ended(&app, &player, &player.launcher, "password change").await;
}

#[actix_web::test]
async fn a_password_reset_ends_the_launcher_session() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_reset").await;
    assert_launcher_token_live(&app, &player).await;

    post(
        &app,
        "/api/v1/auth/password/reset/request",
        None,
        json!({ "email": player.email }),
    )
    .await;
    let token = mailed_link(
        &state,
        &mailbox,
        &player.email,
        "/app/reset-password#token=",
    )
    .await;
    let reset = post(
        &app,
        "/api/v1/auth/password/reset/confirm",
        None,
        json!({ "token": token, "new_password": NEW_PASSWORD }),
    )
    .await;
    assert_eq!(reset.status, 200, "{}", reset.body);

    assert_launcher_token_ended(&app, &player, &player.launcher, "password reset").await;
}

#[actix_web::test]
async fn an_administrator_ending_every_session_ends_the_launcher_session() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_admin").await;
    assert_launcher_token_live(&app, &player).await;

    let ended = admin_send(
        &app,
        &admin,
        Method::POST,
        &format!("/api/v1/admin/users/{}/sessions/revoke", player.id),
        json!({}),
    )
    .await;
    assert_eq!(ended.status, 200, "{}", ended.body);

    assert_launcher_token_ended(&app, &player, &player.launcher, "admin revoke").await;
}

#[actix_web::test]
async fn disabling_the_account_ends_the_launcher_session() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_disable").await;
    assert_launcher_token_live(&app, &player).await;

    let disabled = admin_send(
        &app,
        &admin,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}", player.id),
        json!({ "status": "disabled" }),
    )
    .await;
    assert_eq!(disabled.status, 200, "{}", disabled.body);

    assert_launcher_token_ended(&app, &player, &player.launcher, "disable").await;
}

/// The site's "sign out other sessions" ends the launcher's too, and counts it.
#[actix_web::test]
async fn signing_out_other_sessions_ends_the_launcher_session() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_others").await;
    assert_launcher_token_live(&app, &player).await;

    let others = call(
        &app,
        request(
            Method::DELETE,
            "/api/v1/auth/sessions/others",
            Some(&player.site),
        )
        .to_request(),
    )
    .await;
    assert_eq!(others.status, 200, "{}", others.body);
    assert_eq!(
        others.body["data"]["removed"], 1,
        "the launcher's session, the only other one: {}",
        others.body
    );

    assert_launcher_token_ended(&app, &player, &player.launcher, "sign out others").await;
    // The site session that asked stays.
    let me = call(
        &app,
        request(Method::GET, "/api/v1/auth/me", Some(&player.site)).to_request(),
    )
    .await;
    assert_eq!(me.status, 200, "{}", me.body);
}

/// A refresh keeps the session (its `sid`): a `join` before it still answers `hasJoined`.
#[actix_web::test]
async fn a_refresh_after_join_keeps_has_joined() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_refresh").await;

    let joined = join(&app, &player, &player.launcher, "refresh-server").await;
    assert_eq!(joined.status, 204, "{}", joined.body);
    let refreshed = post(
        &app,
        REFRESH,
        None,
        json!({ "accessToken": player.launcher, "clientToken": player.client }),
    )
    .await;
    assert_eq!(refreshed.status, 200, "{}", refreshed.body);

    let answer = has_joined(&app, &player, "refresh-server").await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.body["id"], player.profile_id.as_str());
}

/// Requiring a password change ends every session of the account, launcher sessions included
/// (Forge's administrative change moves the session version): the old token's refresh answers the
/// protocol's invalid token, so a refresh never meets an account that must change its password.
#[actix_web::test]
async fn requiring_a_password_change_ends_every_launcher_session() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_require").await;
    assert_eq!(
        crate::common::accounts::live_launcher_sessions(&state, "lt_require").await,
        1
    );

    let required = admin_send(
        &app,
        &admin,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}", player.id),
        json!({ "must_change_password": true }),
    )
    .await;
    assert_eq!(required.status, 200, "{}", required.body);

    assert_eq!(
        crate::common::accounts::live_launcher_sessions(&state, "lt_require").await,
        0,
        "every launcher session ended with the requirement"
    );
    let refreshed = post(
        &app,
        REFRESH,
        None,
        json!({ "accessToken": player.launcher, "clientToken": player.client }),
    )
    .await;
    assert_eq!(refreshed.status, 403, "{}", refreshed.body);
    assert_eq!(refreshed.body["error"], "ForbiddenOperationException");
    assert_eq!(refreshed.body["errorMessage"], "Invalid token.");
}

/// An account created with a password change due never gets a launcher session: the launcher's
/// sign-in names the change and issues nothing.
#[actix_web::test]
async fn an_account_created_with_a_required_change_gets_no_launcher_session() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    let created = admin_send(
        &app,
        &admin,
        Method::POST,
        "/api/v1/admin/users",
        json!({
            "username": "lt_created",
            "email": "lt_created@example.org",
            "password": PASSWORD,
            "must_change_password": true
        }),
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.body);

    let refused = authenticate(
        &app,
        "lt_created@example.org",
        PASSWORD,
        "lt-created-client",
    )
    .await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert_eq!(refused.body["error"], "ForbiddenOperationException");
    assert_eq!(
        refused.body["errorMessage"],
        "Change your password on the website before signing in to the launcher."
    );
    assert!(
        refused.body.get("accessToken").is_none(),
        "{}",
        refused.body
    );
    assert_eq!(
        crate::common::accounts::live_launcher_sessions(&state, "lt_created").await,
        0,
        "no launcher session was issued"
    );
}

/// An account that must change its password is told so by the launcher's sign-in, with the
/// protocol's forbidden operation; its old launcher session ended with the requirement.
#[actix_web::test]
async fn a_required_password_change_is_named_to_the_launcher() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    let player = player(&app, &admin, "lt_mustchange").await;

    let required = admin_send(
        &app,
        &admin,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}", player.id),
        json!({ "must_change_password": true }),
    )
    .await;
    assert_eq!(required.status, 200, "{}", required.body);

    let refused = authenticate(&app, &player.email, PASSWORD, &player.client).await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert_eq!(refused.body["error"], "ForbiddenOperationException");
    assert_eq!(
        refused.body["errorMessage"],
        "Change your password on the website before signing in to the launcher."
    );
    // A wrong password still answers the one invalid-credentials message.
    let wrong = authenticate(&app, &player.email, "wrong-password-1", &player.client).await;
    assert_eq!(wrong.status, 403, "{}", wrong.body);
    assert_eq!(
        wrong.body["errorMessage"],
        "Invalid credentials. Invalid username or password."
    );

    assert_launcher_token_ended(&app, &player, &player.launcher, "password change required").await;
}

/// A join made before the account changed answers no `hasJoined` once the change ends the
/// launcher session or bars the account from Yggdrasil access.
#[actix_web::test]
async fn has_joined_follows_the_session_and_the_account_after_join() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    for (name, change) in [
        ("lt_hj_disable", "disable"),
        ("lt_hj_access", "access ban"),
        ("lt_hj_others", "sign out others"),
    ] {
        let player = player(&app, &admin, name).await;
        let joined = join(&app, &player, &player.launcher, name).await;
        assert_eq!(joined.status, 204, "{change}: {}", joined.body);
        let before = has_joined(&app, &player, name).await;
        assert_eq!(before.status, 200, "{change}: {}", before.body);

        let answer = match change {
            "disable" => {
                admin_send(
                    &app,
                    &admin,
                    Method::PATCH,
                    &format!("/api/v1/admin/users/{}", player.id),
                    json!({ "status": "disabled" }),
                )
                .await
            }
            "access ban" => {
                admin_send(
                    &app,
                    &admin,
                    Method::POST,
                    &format!("/api/v1/admin/users/{}/bans", player.id),
                    json!({
                        "scopes": ["com.astercosm.yggdrasil.capability.yggdrasil.access"],
                        "reason": "launcher access withdrawn"
                    }),
                )
                .await
            }
            _ => {
                call(
                    &app,
                    request(
                        Method::DELETE,
                        "/api/v1/auth/sessions/others",
                        Some(&player.site),
                    )
                    .to_request(),
                )
                .await
            }
        };
        assert_eq!(answer.status, 200, "{change}: {}", answer.body);

        let after = has_joined(&app, &player, name).await;
        assert_eq!(after.status, 204, "{change}: {}", after.body);
    }
}
