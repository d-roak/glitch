use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use glitch_risk::{RiskEnvelope, RiskService};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::types::{CreateStrategy, Strategy, StrategyStatus};
use crate::AppState;

pub fn router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(list_strategies, create_strategy))
        .routes(routes!(get_strategy))
}

#[utoipa::path(
    get,
    path = "/strategies",
    tag = "strategies",
    responses((status = 200, description = "List strategies", body = [Strategy]))
)]
pub async fn list_strategies(State(state): State<Arc<AppState>>) -> Json<Vec<Strategy>> {
    Json(state.strategies.read().unwrap().clone())
}

#[utoipa::path(
    post,
    path = "/strategies",
    tag = "strategies",
    request_body = CreateStrategy,
    responses((status = 201, description = "Strategy created", body = Strategy))
)]
pub async fn create_strategy(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateStrategy>,
) -> ApiResult<Json<Strategy>> {
    if body.name.trim().is_empty() {
        return Err(ApiError::BadRequest("name is required".into()));
    }

    let risk_value = body.graph.get("risk").ok_or_else(|| {
        ApiError::BadRequest("strategy graph must declare a risk envelope".into())
    })?;
    let envelope: RiskEnvelope = serde_json::from_value(risk_value.clone())
        .map_err(|e| ApiError::BadRequest(format!("invalid risk envelope: {e}")))?;
    RiskService::validate_envelope(&envelope).map_err(|e| ApiError::BadRequest(e.to_string()))?;

    let now = Utc::now();
    let strategy = Strategy {
        id: Uuid::new_v4(),
        name: body.name,
        description: body.description,
        status: StrategyStatus::Draft,
        graph: body.graph,
        created_at: now,
        updated_at: now,
    };
    state.strategies.write().unwrap().push(strategy.clone());
    Ok(Json(strategy))
}

#[utoipa::path(
    get,
    path = "/strategies/{id}",
    tag = "strategies",
    params(("id" = Uuid, Path, description = "Strategy id")),
    responses(
        (status = 200, description = "Strategy", body = Strategy),
        (status = 404, description = "Not found")
    )
)]
pub async fn get_strategy(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Strategy>> {
    state
        .strategies
        .read()
        .unwrap()
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .map(Json)
        .ok_or(ApiError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;

    fn body(graph: serde_json::Value) -> CreateStrategy {
        CreateStrategy {
            name: "test".into(),
            description: String::new(),
            graph,
        }
    }

    #[tokio::test]
    async fn rejects_missing_risk_envelope() {
        let state = Arc::new(AppState::new());
        let result = create_strategy(
            State(Arc::clone(&state)),
            Json(body(serde_json::json!({ "name": "t", "nodes": [] }))),
        )
        .await;
        match result {
            Err(ApiError::BadRequest(msg)) => assert!(msg.contains("risk envelope")),
            other => panic!("expected BadRequest, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn rejects_envelope_with_out_of_range_leverage() {
        let state = Arc::new(AppState::new());
        let result = create_strategy(
            State(Arc::clone(&state)),
            Json(body(
                serde_json::json!({ "risk": { "max_leverage": 999 }, "nodes": [] }),
            )),
        )
        .await;
        match result {
            Err(ApiError::BadRequest(msg)) => assert!(msg.contains("leverage")),
            other => panic!("expected BadRequest, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn accepts_valid_envelope() {
        let state = Arc::new(AppState::new());
        let result = create_strategy(
            State(Arc::clone(&state)),
            Json(body(serde_json::json!({
                "risk": { "max_leverage": 10, "max_notional_pct_portfolio": "0.05" },
                "nodes": []
            }))),
        )
        .await;
        assert!(result.is_ok());
    }
}
