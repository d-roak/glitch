pub mod health;
pub mod portfolio;
pub mod strategies;
pub mod venues;
pub mod waitlist;

pub mod v1 {
    use utoipa_axum::router::OpenApiRouter;

    use crate::AppState;
    use std::sync::Arc;

    pub fn router() -> OpenApiRouter<Arc<AppState>> {
        OpenApiRouter::new()
            .merge(super::strategies::router())
            .merge(super::portfolio::router())
            .merge(super::venues::router())
            .merge(super::waitlist::router())
    }
}
