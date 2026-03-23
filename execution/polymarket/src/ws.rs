use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tracing::{error, info, warn};

use crate::types::{ApiCredentials, UserEvent, UserOrderEvent, UserTradeEvent};

const USER_WS_URL: &str = "wss://ws-subscriptions-clob.polymarket.com/ws/user";
const PING_INTERVAL: Duration = Duration::from_secs(10);
const INITIAL_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
const MAX_RETRIES: u32 = 10;

pub struct UserWsHandle {
    task: JoinHandle<()>,
    pub rx: mpsc::UnboundedReceiver<UserEvent>,
}

impl UserWsHandle {
    pub fn spawn(creds: ApiCredentials, markets: Vec<String>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(user_ws_loop(creds, markets, tx));
        Self { task, rx }
    }

    pub fn stop(self) {
        self.task.abort();
    }
}

async fn user_ws_loop(
    creds: ApiCredentials,
    markets: Vec<String>,
    tx: mpsc::UnboundedSender<UserEvent>,
) {
    let mut backoff = INITIAL_BACKOFF;
    let mut retries = 0u32;

    loop {
        info!(url = USER_WS_URL, "connecting to Polymarket user WS");

        let ws = match tokio_tungstenite::connect_async(USER_WS_URL).await {
            Ok((ws, _)) => {
                info!("connected to Polymarket user WS");
                backoff = INITIAL_BACKOFF;
                retries = 0;
                ws
            }
            Err(e) => {
                retries += 1;
                if retries > MAX_RETRIES {
                    error!("max reconnects exhausted for user WS");
                    return;
                }
                warn!(err = %e, retry = retries, "user WS connection failed");
                tokio::time::sleep(backoff).await;
                backoff = next_backoff(backoff);
                continue;
            }
        };

        let (mut write, mut read) = ws.split();

        // Subscribe with auth
        let mut subscribe = serde_json::json!({
            "auth": {
                "apiKey": creds.api_key,
                "secret": creds.secret,
                "passphrase": creds.passphrase
            },
            "type": "user"
        });
        if !markets.is_empty() {
            subscribe["markets"] = serde_json::json!(markets);
        }

        if let Err(e) = write
            .send(Message::Text(subscribe.to_string().into()))
            .await
        {
            warn!(err = %e, "failed to send user WS subscribe");
            retries += 1;
            if retries > MAX_RETRIES {
                return;
            }
            tokio::time::sleep(backoff).await;
            backoff = next_backoff(backoff);
            continue;
        }

        let mut ping_interval = tokio::time::interval(PING_INTERVAL);
        ping_interval.tick().await;

        loop {
            tokio::select! {
                msg = read.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            if AsRef::<str>::as_ref(&text) == "PONG" {
                                continue;
                            }
                            match parse_user_event(&text) {
                                Ok(Some(event)) => {
                                    if tx.send(event).is_err() {
                                        info!("user WS receiver dropped, stopping");
                                        return;
                                    }
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    warn!(err = %e, "failed to parse user WS message");
                                }
                            }
                        }
                        Some(Ok(Message::Ping(data))) => {
                            if let Err(e) = write.send(Message::Pong(data)).await {
                                warn!(err = %e, "failed to send pong");
                                break;
                            }
                        }
                        Some(Ok(Message::Close(_))) => {
                            info!("user WS closed");
                            break;
                        }
                        Some(Err(e)) => {
                            error!(err = %e, "user WS error");
                            break;
                        }
                        None => {
                            info!("user WS stream ended");
                            break;
                        }
                        _ => {}
                    }
                }
                _ = ping_interval.tick() => {
                    if let Err(e) = write.send(Message::Text("PING".into())).await {
                        warn!(err = %e, "failed to send PING on user WS");
                        break;
                    }
                }
            }
        }

        retries += 1;
        if retries > MAX_RETRIES {
            error!("max reconnects exhausted for user WS");
            return;
        }
        warn!(retry = retries, "reconnecting user WS");
        tokio::time::sleep(backoff).await;
        backoff = next_backoff(backoff);
    }
}

#[derive(serde::Deserialize)]
struct RawUserMsg {
    #[serde(default)]
    event_type: String,
    #[serde(flatten)]
    rest: serde_json::Value,
}

fn parse_user_event(text: &str) -> Result<Option<UserEvent>, serde_json::Error> {
    let raw: RawUserMsg = serde_json::from_str(text)?;

    match raw.event_type.as_str() {
        "trade" => {
            let trade: UserTradeEvent = serde_json::from_value(raw.rest)?;
            Ok(Some(UserEvent::Trade(trade)))
        }
        "order" => {
            let order: UserOrderEvent = serde_json::from_value(raw.rest)?;
            Ok(Some(UserEvent::Order(order)))
        }
        _ => Ok(None),
    }
}

fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(MAX_BACKOFF)
}
