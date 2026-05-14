pub mod error;
pub mod openapi;
pub mod routes;
pub mod state;
pub mod types;
pub mod waitlist;

use std::sync::Arc;

use axum::Router;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

pub use state::AppState;

pub fn build_router(state: Arc<AppState>) -> (Router, utoipa::openapi::OpenApi) {
    let (router, api) = OpenApiRouter::with_openapi(openapi::ApiDoc::openapi())
        .nest("/v1", routes::v1::router())
        .merge(OpenApiRouter::new().routes(utoipa_axum::routes!(routes::health::get_health)))
        .split_for_parts();

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let router = router
        .with_state(state)
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    (router, api)
}
