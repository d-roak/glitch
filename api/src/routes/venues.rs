use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::types::Venue;
use crate::AppState;

pub fn router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new().routes(routes!(list_venues))
}

#[utoipa::path(
    get,
    path = "/venues",
    tag = "venues",
    responses((status = 200, description = "Connected venue accounts", body = [Venue]))
)]
pub async fn list_venues(State(state): State<Arc<AppState>>) -> Json<Vec<Venue>> {
    Json(state.venues.read().unwrap().clone())
}
