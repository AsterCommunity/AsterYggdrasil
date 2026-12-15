//! Test requests as a client sends them: every request carries a connection peer, as a TCP
//! listener gives it, and the test site's `Host`. Forge's client-address middleware answers a request without a peer with
//! a 500 by design (a listener without peers, such as a Unix socket, is a wiring mistake), so a
//! bare `TestRequest` never reaches a route.

use actix_web::test::TestRequest;

/// The peer every test request comes from, unless a test sets its own (`.peer_addr(..)` after
/// these replaces it).
pub const TEST_PEER: &str = "198.51.100.20:40000";

/// The host every test request names: the test site's own (`common::BROWSER_ORIGIN`), as a
/// browser sends it. The client-address middleware resolves the request's origin from it.
pub const TEST_HOST: &str = "localhost:8080";

fn from_peer(request: TestRequest) -> TestRequest {
    request
        .peer_addr(TEST_PEER.parse().expect("the test peer address parses"))
        .insert_header(("Host", TEST_HOST))
}

/// `GET`, from [`TEST_PEER`].
pub fn get() -> TestRequest {
    from_peer(TestRequest::get())
}

/// `POST`, from [`TEST_PEER`].
pub fn post() -> TestRequest {
    from_peer(TestRequest::post())
}

/// `PUT`, from [`TEST_PEER`].
pub fn put() -> TestRequest {
    from_peer(TestRequest::put())
}

/// `PATCH`, from [`TEST_PEER`].
pub fn patch() -> TestRequest {
    from_peer(TestRequest::patch())
}

/// `DELETE`, from [`TEST_PEER`].
pub fn delete() -> TestRequest {
    from_peer(TestRequest::delete())
}

/// A request with the default method (`GET`) for a test that sets its own, from [`TEST_PEER`].
pub fn default() -> TestRequest {
    from_peer(TestRequest::default())
}

/// The status and JSON body (`Null` when there is none) of `app`'s answer to `req`, whether a
/// route answered or a middleware refused it (an error the stack hands back, rendered as the
/// server renders it).
pub async fn answer<S, B>(
    app: &S,
    req: actix_http::Request,
) -> (actix_web::http::StatusCode, serde_json::Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let (status, bytes) = match actix_web::test::try_call_service(app, req).await {
        Ok(response) => (
            response.status(),
            actix_web::test::read_body(response).await,
        ),
        Err(error) => {
            let response = error.error_response();
            let status = response.status();
            let bytes = actix_web::body::to_bytes(response.into_body())
                .await
                .unwrap_or_default();
            (status, bytes)
        }
    };
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}
