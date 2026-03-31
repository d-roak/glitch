use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use crate::auth;
use crate::types::{ApiCredentials, HeartbeatResponse};

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(5);

pub struct HeartbeatHandle {
    task: JoinHandle<()>,
}

impl HeartbeatHandle {
    pub fn spawn(host: String, funder: String, creds: ApiCredentials) -> Self {
        let task = tokio::spawn(heartbeat_loop(host, funder, creds));
        Self { task }
    }

    pub fn stop(self) {
        self.task.abort();
    }
}

async fn heartbeat_loop(host: String, funder: String, creds: ApiCredentials) {
    let http = Client::new();
    let heartbeat_id = Arc::new(Mutex::new(String::new()));
    let mut interval = tokio::time::interval(HEARTBEAT_INTERVAL);

    info!("heartbeat started");

    loop {
        interval.tick().await;

        let current_id = heartbeat_id.lock().await.clone();
        let body = serde_json::json!({ "heartbeat_id": current_id });
        let body_str = serde_json::to_string(&body).unwrap_or_default();
        let path = "/v1/trade/heartbeat";

        let headers = match auth::build_l2_headers(&creds, "POST", path, &body_str) {
            Ok(h) => h,
            Err(e) => {
                error!(err = %e, "failed to build L2 headers for heartbeat");
                continue;
            }
        };

        let result = http
            .post(format!("{host}{path}"))
            .header("POLY_ADDRESS", &funder)
            .header("POLY_API_KEY", &headers.api_key)
            .header("POLY_SIGNATURE", &headers.signature)
            .header("POLY_TIMESTAMP", &headers.timestamp)
            .header("POLY_PASSPHRASE", &headers.passphrase)
            .json(&body)
            .send()
            .await;

        match result {
            Ok(resp) => {
                if resp.status().is_success() {
                    match resp.json::<HeartbeatResponse>().await {
                        Ok(hr) => {
                            *heartbeat_id.lock().await = hr.heartbeat_id;
                        }
                        Err(e) => {
                            warn!(err = %e, "failed to parse heartbeat response");
                        }
                    }
                } else {
                    // On 400, server returns the correct heartbeat_id
                    let status = resp.status();
                    match resp.json::<HeartbeatResponse>().await {
                        Ok(hr) => {
                            warn!(
                                status = %status,
                                "heartbeat rejected, updating ID"
                            );
                            *heartbeat_id.lock().await = hr.heartbeat_id;
                        }
                        Err(e) => {
                            error!(status = %status, err = %e, "heartbeat failed");
                        }
                    }
                }
            }
            Err(e) => {
                error!(err = %e, "heartbeat request failed");
            }
        }
    }
}
