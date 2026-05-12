use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use axum::Json;
use chrono::Utc;
use tokio::time::{interval, Duration};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::types::Portfolio;
use crate::AppState;

pub fn router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(get_portfolio))
        .route("/streams/portfolio", get(stream_portfolio))
}

#[utoipa::path(
    get,
    path = "/portfolio",
    tag = "portfolio",
    responses((status = 200, description = "Aggregated portfolio", body = Portfolio))
)]
pub async fn get_portfolio(State(state): State<Arc<AppState>>) -> Json<Portfolio> {
    let mut p = state.portfolio.read().unwrap().clone();
    p.as_of = Utc::now();
    Json(p)
}

pub async fn stream_portfolio(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> Response {
    ws.on_upgrade(move |socket| portfolio_socket(socket, state))
}

async fn portfolio_socket(mut socket: WebSocket, state: Arc<AppState>) {
    let mut tick = interval(Duration::from_secs(2));
    loop {
        tick.tick().await;
        let mut p = state.portfolio.read().unwrap().clone();
        p.as_of = Utc::now();
        let payload = match serde_json::to_string(&p) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if socket.send(Message::Text(payload)).await.is_err() {
            break;
        }
    }
}
