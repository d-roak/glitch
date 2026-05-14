//! Thin client for getwaitlist.com's signup API.
//!
//! The default `WaitlistConfig` ships the real Glitch waitlist id —
//! getwaitlist.com waitlist ids are not secrets (they're echoed back from
//! any client-side signup widget the service hosts), so hardcoding the
//! default keeps deploys zero-config.
//!
//! Overrides via env:
//!
//! - `GLITCH_WAITLIST_ID` — numeric waitlist id from the getwaitlist.com
//!   dashboard. Defaults to [`DEFAULT_WAITLIST_ID`].
//! - `GLITCH_WAITLIST_BASE_URL` — override the upstream base URL. Defaults
//!   to `https://api.getwaitlist.com`. Tests point this at a wiremock.
//!
//! The route handler is at `routes/waitlist.rs`. It forwards the email
//! plus optional `source` as metadata to the upstream and surfaces the
//! upstream's response back to the webapp.

use std::env;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_BASE_URL: &str = "https://api.getwaitlist.com";
/// Glitch's waitlist id on getwaitlist.com. Not sensitive.
pub const DEFAULT_WAITLIST_ID: u64 = 32819;

#[derive(Debug, Clone)]
pub struct WaitlistConfig {
    pub waitlist_id: u64,
    pub base_url: String,
}

impl Default for WaitlistConfig {
    fn default() -> Self {
        Self {
            waitlist_id: DEFAULT_WAITLIST_ID,
            base_url: DEFAULT_BASE_URL.into(),
        }
    }
}

impl WaitlistConfig {
    /// Resolve the config from env vars, falling back to [`Self::default`]
    /// for any field that's unset. Returns the parsed id with a
    /// `tracing::warn!` if `GLITCH_WAITLIST_ID` is set but unparseable.
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(raw) = env::var("GLITCH_WAITLIST_ID") {
            match raw.trim().parse::<u64>() {
                Ok(id) => config.waitlist_id = id,
                Err(_) => {
                    tracing::warn!(
                        value = %raw,
                        "GLITCH_WAITLIST_ID is set but not a positive integer — falling back to default"
                    );
                }
            }
        }
        if let Ok(url) = env::var("GLITCH_WAITLIST_BASE_URL") {
            if !url.trim().is_empty() {
                config.base_url = url;
            }
        }
        config
    }
}

#[derive(Debug)]
pub struct WaitlistClient {
    config: WaitlistConfig,
    http: Client,
}

#[derive(Debug, Error)]
pub enum WaitlistError {
    #[error("email is required")]
    Empty,
    #[error("email is not valid")]
    Invalid,
    /// Upstream rejected the signup (4xx that we pass through as a 400).
    #[error("upstream rejected: {0}")]
    Rejected(String),
    #[error("upstream error: {0}")]
    Upstream(String),
}

#[derive(Debug, Serialize)]
struct SignupBody<'a> {
    email: &'a str,
    waitlist_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    referral_link: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata: Option<serde_json::Value>,
}

/// Subset of getwaitlist.com's signup response we care about.
/// Extra fields are ignored.
#[derive(Debug, Clone, Deserialize)]
pub struct UpstreamSignup {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub priority: Option<u64>,
    #[serde(default)]
    pub referral_link: Option<String>,
    #[serde(default)]
    pub amount_referred: Option<u64>,
    #[serde(default)]
    pub email: Option<String>,
    /// Whether the user has clicked the link in the verification email.
    /// Defaults to false for fresh signups; flipped to true by upstream
    /// after the user verifies.
    #[serde(default)]
    pub verified: bool,
}

/// Subset of getwaitlist.com's leaderboard entry we care about.
#[derive(Debug, Clone, Deserialize)]
pub struct UpstreamLeaderboardEntry {
    #[serde(default)]
    pub priority: Option<u64>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub amount_referred: Option<u64>,
    #[serde(default)]
    pub referral_link: Option<String>,
}

/// Result of a leaderboard fetch. `Inactive` matches the upstream
/// `FEATURE_INACTIVE` reply for a waitlist that hasn't turned on the
/// leaderboard feature in the getwaitlist dashboard.
#[derive(Debug, Clone)]
pub enum LeaderboardResult {
    Active(Vec<UpstreamLeaderboardEntry>),
    Inactive,
}

#[derive(Debug, Deserialize)]
struct UpstreamErrorBody {
    error_code: Option<String>,
}

impl WaitlistClient {
    pub fn new(config: WaitlistConfig) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(8))
            .user_agent(concat!("glitch-api/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("reqwest client");
        Self { config, http }
    }

    pub fn waitlist_id(&self) -> u64 {
        self.config.waitlist_id
    }

    pub async fn signup(
        &self,
        raw_email: &str,
        source: Option<&str>,
        referral_link: Option<&str>,
    ) -> Result<UpstreamSignup, WaitlistError> {
        let email = normalize_email(raw_email)?;

        // Check the canonical state first: getwaitlist's POST endpoint
        // always returns `verified: false` (it represents a fresh signup
        // claim, not a state read), so re-POSTing for an already-verified
        // email would otherwise show the "check your email" panel
        // forever. The GET endpoint reflects actual verification status.
        if let Ok(existing) = self.lookup_by_email(&email).await {
            if existing.verified {
                return Ok(existing);
            }
        }

        let metadata = source.map(|s| serde_json::json!({ "source": s }));
        let referral_link = referral_link
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let body = SignupBody {
            email: &email,
            waitlist_id: self.config.waitlist_id,
            referral_link,
            metadata,
        };
        let url = format!("{}/api/v1/signup", self.config.base_url.trim_end_matches('/'));
        let response = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))?;

        let status = response.status();
        if status.is_client_error() {
            let text = response.text().await.unwrap_or_default();
            return Err(WaitlistError::Rejected(text));
        }
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(WaitlistError::Upstream(format!(
                "status={status} body={text}"
            )));
        }
        response
            .json::<UpstreamSignup>()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))
    }

    /// Look up a signup by email (the unauthenticated
    /// `GET /api/v1/signup` endpoint with `email=…&waitlist_id=…`).
    /// Returns [`WaitlistError::Rejected`] when the email isn't on the
    /// waitlist (upstream `NO_SIGNUP_FOUND`).
    pub async fn lookup_by_email(&self, email: &str) -> Result<UpstreamSignup, WaitlistError> {
        let trimmed = email.trim();
        if trimmed.is_empty() {
            return Err(WaitlistError::Empty);
        }
        let url = format!(
            "{}/api/v1/signup",
            self.config.base_url.trim_end_matches('/')
        );
        let response = self
            .http
            .get(&url)
            .query(&[
                ("email", trimmed.to_string()),
                ("waitlist_id", self.config.waitlist_id.to_string()),
            ])
            .send()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))?;

        let status = response.status();
        if status.is_client_error() {
            let text = response.text().await.unwrap_or_default();
            return Err(WaitlistError::Rejected(text));
        }
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(WaitlistError::Upstream(format!(
                "status={status} body={text}"
            )));
        }
        response
            .json::<UpstreamSignup>()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))
    }

    /// Look up a signup by its waiter uuid (the unauthenticated
    /// `GET /api/v1/signup` endpoint with `uuid=…&waitlist_id=…`). Used
    /// by the email-verification landing flow: the link in the
    /// verification email points back to our domain with `?waiter_uuid=`,
    /// the upstream has already flipped `verified=true` server-side, and
    /// we read it back to render the personalized panel.
    pub async fn lookup_by_uuid(&self, uuid: &str) -> Result<UpstreamSignup, WaitlistError> {
        let trimmed = uuid.trim();
        if trimmed.is_empty() {
            return Err(WaitlistError::Empty);
        }
        let url = format!(
            "{}/api/v1/signup",
            self.config.base_url.trim_end_matches('/')
        );
        let response = self
            .http
            .get(&url)
            .query(&[
                ("uuid", trimmed.to_string()),
                ("waitlist_id", self.config.waitlist_id.to_string()),
            ])
            .send()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))?;

        let status = response.status();
        if status.is_client_error() {
            let text = response.text().await.unwrap_or_default();
            return Err(WaitlistError::Rejected(text));
        }
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(WaitlistError::Upstream(format!(
                "status={status} body={text}"
            )));
        }
        response
            .json::<UpstreamSignup>()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))
    }

    /// Fetch the leaderboard from getwaitlist.com.
    ///
    /// Upstream replies `400 FEATURE_INACTIVE` when the waitlist owner
    /// hasn't enabled the leaderboard in their getwaitlist dashboard;
    /// we surface that as [`LeaderboardResult::Inactive`] so the webapp
    /// can render a "be the first to refer" placeholder instead of an
    /// error.
    pub async fn leaderboard(&self) -> Result<LeaderboardResult, WaitlistError> {
        let url = format!(
            "{}/api/v1/waitlist/{}/leaderboard",
            self.config.base_url.trim_end_matches('/'),
            self.config.waitlist_id
        );
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| WaitlistError::Upstream(err.to_string()))?;

        let status = response.status();
        if status.is_success() {
            // Some deployments return either a bare array or an object
            // wrapping `leaderboard`. Try both.
            let value: serde_json::Value = response
                .json()
                .await
                .map_err(|err| WaitlistError::Upstream(err.to_string()))?;
            let entries = parse_leaderboard(value);
            return Ok(LeaderboardResult::Active(entries));
        }

        if status.is_client_error() {
            let body: UpstreamErrorBody = response.json().await.unwrap_or(UpstreamErrorBody {
                error_code: None,
            });
            if body.error_code.as_deref() == Some("FEATURE_INACTIVE") {
                return Ok(LeaderboardResult::Inactive);
            }
            return Err(WaitlistError::Rejected(
                body.error_code.unwrap_or_else(|| status.to_string()),
            ));
        }

        Err(WaitlistError::Upstream(format!("status={status}")))
    }
}

fn parse_leaderboard(value: serde_json::Value) -> Vec<UpstreamLeaderboardEntry> {
    let array = match &value {
        serde_json::Value::Array(items) => items.clone(),
        serde_json::Value::Object(map) => map
            .get("leaderboard")
            .or_else(|| map.get("entries"))
            .or_else(|| map.get("data"))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    array
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect()
}

fn normalize_email(raw: &str) -> Result<String, WaitlistError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WaitlistError::Empty);
    }
    if trimmed.len() > 320 || !looks_like_email(trimmed) {
        return Err(WaitlistError::Invalid);
    }
    Ok(trimmed.to_lowercase())
}

fn looks_like_email(s: &str) -> bool {
    let mut parts = s.splitn(2, '@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !s.contains(' ')
        && !s.contains('\n')
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    /// Mock the lookup-by-email pre-check that `signup()` does before
    /// POSTing — return the upstream's `NO_SIGNUP_FOUND` 400 so the test
    /// proceeds to the POST path. Tests that want to exercise the
    /// "already verified, skip POST" branch should instead mount their
    /// own GET responder.
    async fn mock_email_lookup_not_found(mock: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/api/v1/signup"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error_code": "NO_SIGNUP_FOUND",
                "status_code": 400
            })))
            .mount(mock)
            .await;
    }

    fn first_post(reqs: &[Request]) -> &Request {
        reqs.iter()
            .find(|r| r.method.as_str() == "POST")
            .expect("expected at least one POST request")
    }

    #[tokio::test]
    async fn forwards_signup_with_metadata() {
        let mock = MockServer::start().await;
        mock_email_lookup_not_found(&mock).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/signup"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": 42,
                "priority": 7,
                "email": "alice@example.com"
            })))
            .mount(&mock)
            .await;

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        let ack = client
            .signup("Alice@Example.com", Some("landing"), None)
            .await
            .unwrap();
        assert_eq!(ack.id, Some(42));
        assert_eq!(ack.priority, Some(7));

        // Verify the upstream POST payload shape.
        let reqs = mock.received_requests().await.unwrap();
        let req = first_post(&reqs);
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["email"], "alice@example.com");
        assert_eq!(body["waitlist_id"], 12345);
        assert_eq!(body["metadata"]["source"], "landing");
    }

    #[tokio::test]
    async fn signup_forwards_referral_link() {
        let mock = MockServer::start().await;
        mock_email_lookup_not_found(&mock).await;
        Mock::given(method("POST"))
            .and(path("/api/v1/signup"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .mount(&mock)
            .await;

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        client
            .signup(
                "carol@example.com",
                None,
                Some("https://glitch.trading?ref_id=ABC"),
            )
            .await
            .unwrap();

        let reqs = mock.received_requests().await.unwrap();
        let req = first_post(&reqs);
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["referral_link"], "https://glitch.trading?ref_id=ABC");
    }

    #[tokio::test]
    async fn signup_short_circuits_when_already_verified_upstream() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/signup"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "uuid": "abc",
                "verified": true,
                "priority": 4,
                "amount_referred": 1
            })))
            .mount(&mock)
            .await;
        // No POST mock — if signup() POSTs, the call hangs/fails.

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        let ack = client
            .signup("dana@example.com", None, None)
            .await
            .unwrap();
        assert!(ack.verified);
        assert_eq!(ack.priority, Some(4));

        let reqs = mock.received_requests().await.unwrap();
        assert!(reqs.iter().all(|r| r.method.as_str() == "GET"), "expected no POST");
    }

    #[tokio::test]
    async fn rejects_invalid_email_before_calling_upstream() {
        // No mock — the test fails with a connection error if the client
        // actually reaches out.
        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: "http://127.0.0.1:1".into(),
        });
        assert!(matches!(
            client.signup("", None, None).await,
            Err(WaitlistError::Empty)
        ));
        assert!(matches!(
            client.signup("not-an-email", None, None).await,
            Err(WaitlistError::Invalid)
        ));
    }

    #[tokio::test]
    async fn leaderboard_inactive_when_upstream_disabled() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/waitlist/12345/leaderboard"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error_code": "FEATURE_INACTIVE",
                "error_string": "off",
                "status_code": 400
            })))
            .mount(&mock)
            .await;

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        let r = client.leaderboard().await.unwrap();
        assert!(matches!(r, LeaderboardResult::Inactive));
    }

    #[tokio::test]
    async fn leaderboard_parses_active_response() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/waitlist/12345/leaderboard"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"priority": 1, "email": "a***@x.io", "amount_referred": 7, "referral_link": "https://x/a"},
                {"priority": 2, "email": "b***@x.io", "amount_referred": 3}
            ])))
            .mount(&mock)
            .await;

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        let entries = match client.leaderboard().await.unwrap() {
            LeaderboardResult::Active(entries) => entries,
            LeaderboardResult::Inactive => panic!("expected active"),
        };
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].amount_referred, Some(7));
        assert_eq!(entries[1].priority, Some(2));
    }

    #[tokio::test]
    async fn lookup_by_uuid_returns_verified_state() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/signup"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "uuid": "abc",
                "priority": 7,
                "amount_referred": 2,
                "referral_link": "https://example/?ref_id=foo",
                "verified": true
            })))
            .mount(&mock)
            .await;

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        let signup = client.lookup_by_uuid("abc").await.unwrap();
        assert!(signup.verified);
        assert_eq!(signup.priority, Some(7));
        assert_eq!(signup.amount_referred, Some(2));

        let req: &Request = &mock.received_requests().await.unwrap()[0];
        let url = req.url.to_string();
        assert!(url.contains("uuid=abc"), "url: {url}");
        assert!(url.contains("waitlist_id=12345"), "url: {url}");
    }

    #[tokio::test]
    async fn passes_through_upstream_4xx() {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/signup"))
            .respond_with(ResponseTemplate::new(400).set_body_string("bad waitlist id"))
            .mount(&mock)
            .await;

        let client = WaitlistClient::new(WaitlistConfig {
            waitlist_id: 12345,
            base_url: mock.uri(),
        });
        let err = client
            .signup("alice@example.com", None, None)
            .await
            .expect_err("expected upstream rejection");
        assert!(matches!(err, WaitlistError::Rejected(_)));
    }
}
