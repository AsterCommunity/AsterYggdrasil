//! Test requests as a client sends them: every request carries a connection peer, as a TCP
//! listener gives it. Forge's client-address middleware answers a request without a peer with
//! a 500 by design (a listener without peers, such as a Unix socket, is a wiring mistake), so a
//! bare `TestRequest` never reaches a route.

use actix_web::test::TestRequest;

/// The peer every test request comes from, unless a test sets its own (`.peer_addr(..)` after
/// these replaces it).
pub const TEST_PEER: &str = "198.51.100.20:40000";

fn from_peer(request: TestRequest) -> TestRequest {
    request.peer_addr(TEST_PEER.parse().expect("the test peer address parses"))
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
