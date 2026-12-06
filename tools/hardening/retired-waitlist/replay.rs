//! Test-only adapter for the archived API modules.
#![cfg(test)]
#![allow(dead_code)]

#[path = "api/src/error.rs"]
mod error;
#[path = "api/src/routes/waitlist.rs"]
mod route;
#[path = "api/src/types.rs"]
mod types;
#[path = "api/src/waitlist.rs"]
mod waitlist;

mod state {
    use crate::waitlist::{WaitlistClient, WaitlistConfig};

    // The historical waitlist routes only access this field.
    pub struct AppState {
        pub waitlist: WaitlistClient,
    }

    impl AppState {
        pub fn new_for_tests() -> Self {
            Self::with_upstream("http://127.0.0.1:1".into())
        }

        pub fn with_upstream(base_url: String) -> Self {
            Self {
                waitlist: WaitlistClient::new(WaitlistConfig {
                    waitlist_id: super::properties::WAITLIST_ID,
                    base_url,
                }),
            }
        }
    }
}

use state::AppState;

mod properties {
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::sync::Arc;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed, TestRunner};
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    pub const WAITLIST_ID: u64 = 12345;
    const UPSTREAM_PATH: &str = "/api/v1/signup";

    fn runner() -> TestRunner {
        TestRunner::new(Config {
            cases: 64,
            rng_seed: RngSeed::Fixed(319),
            failure_persistence: None,
            ..Config::default()
        })
    }

    async fn stub() -> MockServer {
        let listener = std::net::TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .expect("bind upstream to IPv4 loopback");
        MockServer::builder().listener(listener).start().await
    }

    async fn submit(mock: &MockServer, payload: Value) -> Value {
        let (router, _) = crate::route::router()
            .with_state(Arc::new(crate::AppState::with_upstream(mock.uri())))
            .split_for_parts();
        let reply = router
            .oneshot(
                Request::post("/waitlist")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let body = to_bytes(reply.into_body(), 4096).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn forwards_referral_and_serializes_verification() {
        let identities = ("[a-z0-9]{1,24}", "[A-Za-z0-9_-]{1,32}", any::<bool>());
        // Proptest's runner is synchronous. Keep shrinking outside the async runtime.
        tokio::task::spawn_blocking(move || {
            let runtime = tokio::runtime::Handle::current();
            runner()
                .run(&identities, |(name, code, verified)| {
                    runtime.block_on(async {
                        let mock = stub().await;
                        Mock::given(method("GET"))
                            .and(path(UPSTREAM_PATH))
                            .respond_with(ResponseTemplate::new(400).set_body_json(json!({
                                "error_code": "NO_SIGNUP_FOUND"
                            })))
                            .mount(&mock)
                            .await;
                        Mock::given(method("POST"))
                            .and(path(UPSTREAM_PATH))
                            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                                "verified": verified
                            })))
                            .mount(&mock)
                            .await;
                        let email = format!("{name}@example.test");
                        let referral = format!("https://example.test/?ref_id={code}");
                        let reply = submit(
                            &mock,
                            json!({"email": email, "referral_link": format!(" {referral} ")}),
                        )
                        .await;
                        let requests = mock.received_requests().await.unwrap();
                        let posts: Vec<_> = requests
                            .iter()
                            .filter(|request| request.method.as_str() == "POST")
                            .collect();
                        prop_assert_eq!(posts.len(), 1);
                        let body: Value = posts[0].body_json().unwrap();
                        prop_assert_eq!(body["email"].as_str(), Some(email.as_str()));
                        prop_assert_eq!(body["waitlist_id"].as_u64(), Some(WAITLIST_ID));
                        prop_assert_eq!(
                            (body["referral_link"].as_str(), reply["verified"].as_bool()),
                            (Some(referral.as_str()), Some(verified))
                        );
                        Ok(())
                    })
                })
                .unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn verified_identity_skips_signup_post() {
        let identities = ("[A-Z]{1,12}", "[a-z0-9]{1,16}", 1_u64..10000, 0_u64..1000);
        tokio::task::spawn_blocking(move || {
            let runtime = tokio::runtime::Handle::current();
            runner()
                .run(&identities, |(prefix, tag, priority, referred)| {
                    runtime.block_on(async {
                        let mock = stub().await;
                        let email = format!("{prefix}+{tag}@Example.test");
                        let canonical = email.to_ascii_lowercase();
                        let referral = format!("https://example.test/?ref_id={tag}");
                        Mock::given(method("GET"))
                            .and(path(UPSTREAM_PATH))
                            .and(query_param("email", canonical.as_str()))
                            .and(query_param("waitlist_id", WAITLIST_ID.to_string()))
                            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                                "verified": true,
                                "priority": priority,
                                "amount_referred": referred,
                                "referral_link": referral
                            })))
                            .mount(&mock)
                            .await;
                        Mock::given(method("POST"))
                            .and(path(UPSTREAM_PATH))
                            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                                "verified": false
                            })))
                            .mount(&mock)
                            .await;
                        let reply = submit(&mock, json!({"email": format!(" {email} ")})).await;
                        let requests = mock.received_requests().await.unwrap();
                        let methods: Vec<_> = requests
                            .iter()
                            .map(|request| request.method.as_str())
                            .collect();
                        prop_assert_eq!(methods, ["GET"]);
                        prop_assert_eq!(reply["verified"].as_bool(), Some(true));
                        prop_assert_eq!(reply["priority"].as_u64(), Some(priority));
                        prop_assert_eq!(reply["amount_referred"].as_u64(), Some(referred));
                        prop_assert_eq!(reply["referral_link"].as_str(), Some(referral.as_str()));
                        Ok(())
                    })
                })
                .unwrap();
        })
        .await
        .unwrap();
    }
}
