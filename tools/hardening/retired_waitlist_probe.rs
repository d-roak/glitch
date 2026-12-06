use crate::waitlist::{UpstreamSignup, WaitlistClient, WaitlistConfig, WaitlistError};
use proptest::prelude::*;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn signup(
    client: &WaitlistClient,
    email: &str,
    referral: Option<&str>,
) -> Result<UpstreamSignup, WaitlistError> {
    client.signup(email, None, referral).await
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn client(server: &MockServer) -> WaitlistClient {
    WaitlistClient::new(WaitlistConfig {
        waitlist_id: 1,
        base_url: server.uri(),
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn verified_identity_avoids_reposting(identity in 1u32..1_000_000) {
        runtime().block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET")).and(path("/api/v1/signup"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "verified": true,
                    "priority": identity,
                }))).mount(&server).await;
            Mock::given(method("POST")).and(path("/api/v1/signup"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"verified": false})))
                .mount(&server).await;
            let response = signup(&client(&server), &format!("guest{identity}@example.test"), None)
                .await.unwrap();
            prop_assert!(response.verified);
            let requests = server.received_requests().await.unwrap();
            prop_assert!(requests.iter().all(|request| request.method.as_str() == "GET"));
            Ok(())
        })?;
    }

    #[test]
    fn signup_preserves_generated_referral(referral_id in 1u32..1_000_000) {
        runtime().block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST")).and(path("/api/v1/signup"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
                .mount(&server).await;
            let referral = format!("https://example.test/?ref_id={referral_id}");
            signup(&client(&server), "guest@example.test", Some(&referral)).await.unwrap();
            let requests = server.received_requests().await.unwrap();
            let post = requests.iter().find(|request| request.method.as_str() == "POST").unwrap();
            let body: serde_json::Value = serde_json::from_slice(&post.body).unwrap();
            prop_assert_eq!(body["referral_link"].as_str(), Some(referral.as_str()));
            Ok(())
        })?;
    }
}
