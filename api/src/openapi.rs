use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Glitch API",
        version = "0.1.0",
        description = "Public gateway for Glitch — strategy submission, portfolio, venues."
    ),
    tags(
        (name = "system", description = "Health and metadata"),
        (name = "strategies", description = "Strategy-graph submission and inspection"),
        (name = "portfolio", description = "Aggregated portfolio state"),
        (name = "venues", description = "Connected venue accounts"),
        (name = "waitlist", description = "Early-access waitlist proxy (getwaitlist.com)")
    )
)]
pub struct ApiDoc;
