use std::sync::Arc;

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::error::{ApiError, ApiResult};
use crate::types::{
    WaitlistAck, WaitlistLeaderboard, WaitlistLeaderboardEntry, WaitlistSubmission,
    WaitlistVerification,
};
use crate::waitlist::{LeaderboardResult, WaitlistError};
use crate::AppState;

pub fn router() -> OpenApiRouter<Arc<AppState>> {
    OpenApiRouter::new()
        .routes(routes!(submit_waitlist))
        .routes(routes!(get_waitlist_leaderboard))
        .routes(routes!(get_waitlist_verification))
}

#[utoipa::path(
    post,
    path = "/waitlist",
    tag = "waitlist",
    request_body = WaitlistSubmission,
    responses(
        (status = 200, description = "Email queued at getwaitlist.com", body = WaitlistAck),
        (status = 400, description = "Invalid email"),
        (status = 503, description = "Waitlist upstream temporarily unavailable")
    )
)]
pub async fn submit_waitlist(
    State(state): State<Arc<AppState>>,
    Json(body): Json<WaitlistSubmission>,
) -> ApiResult<Json<WaitlistAck>> {
    match state
        .waitlist
        .signup(
            &body.email,
            body.source.as_deref(),
            body.referral_link.as_deref(),
        )
        .await
    {
        Ok(signup) => Ok(Json(WaitlistAck {
            status: "queued",
            priority: signup.priority,
            referral_link: signup.referral_link,
            amount_referred: signup.amount_referred,
            verified: signup.verified,
        })),
        Err(WaitlistError::Empty | WaitlistError::Invalid) => {
            Err(ApiError::BadRequest("a valid email is required".into()))
        }
        Err(WaitlistError::Rejected(msg)) => {
            tracing::warn!(%msg, "upstream rejected waitlist signup");
            Err(ApiError::BadRequest(format!("upstream rejected: {msg}")))
        }
        Err(WaitlistError::Upstream(msg)) => {
            tracing::error!(%msg, "waitlist upstream failure");
            Err(ApiError::ServiceUnavailable(
                "waitlist upstream temporarily unavailable".into(),
            ))
        }
    }
}

#[utoipa::path(
    get,
    path = "/waitlist/leaderboard",
    tag = "waitlist",
    responses(
        (status = 200, description = "Leaderboard from getwaitlist.com", body = WaitlistLeaderboard),
        (status = 503, description = "Waitlist upstream temporarily unavailable")
    )
)]
pub async fn get_waitlist_leaderboard(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<WaitlistLeaderboard>> {
    match state.waitlist.leaderboard().await {
        Ok(LeaderboardResult::Active(entries)) => Ok(Json(WaitlistLeaderboard {
            status: "active",
            entries: entries
                .into_iter()
                .map(|e| WaitlistLeaderboardEntry {
                    priority: e.priority,
                    email: e.email,
                    amount_referred: e.amount_referred.unwrap_or(0),
                    referral_link: e.referral_link,
                })
                .collect(),
        })),
        Ok(LeaderboardResult::Inactive) => Ok(Json(WaitlistLeaderboard {
            status: "inactive",
            entries: Vec::new(),
        })),
        Err(WaitlistError::Rejected(msg)) => {
            tracing::warn!(%msg, "upstream rejected leaderboard request");
            Err(ApiError::BadRequest(format!("upstream: {msg}")))
        }
        Err(err) => {
            tracing::error!(%err, "waitlist leaderboard failure");
            Err(ApiError::ServiceUnavailable(
                "waitlist upstream temporarily unavailable".into(),
            ))
        }
    }
}

/// Query for the verification landing endpoint. The webapp reads
/// `?waiter_uuid=…` off the URL when getwaitlist redirects the user
/// back after they click the verification link, then calls this with
/// the same value.
#[derive(Debug, Deserialize, IntoParams)]
pub struct VerificationQuery {
    pub uuid: String,
}

#[utoipa::path(
    get,
    path = "/waitlist/verify",
    tag = "waitlist",
    params(VerificationQuery),
    responses(
        (status = 200, description = "Signup status for the given waiter uuid", body = WaitlistVerification),
        (status = 400, description = "Missing or unknown uuid"),
        (status = 503, description = "Waitlist upstream temporarily unavailable")
    )
)]
pub async fn get_waitlist_verification(
    State(state): State<Arc<AppState>>,
    Query(q): Query<VerificationQuery>,
) -> ApiResult<Json<WaitlistVerification>> {
    match state.waitlist.lookup_by_uuid(&q.uuid).await {
        Ok(signup) => Ok(Json(WaitlistVerification {
            verified: signup.verified,
            priority: signup.priority,
            referral_link: signup.referral_link,
            amount_referred: signup.amount_referred.unwrap_or(0),
        })),
        Err(WaitlistError::Empty | WaitlistError::Invalid) => {
            Err(ApiError::BadRequest("a waiter uuid is required".into()))
        }
        Err(WaitlistError::Rejected(msg)) => {
            tracing::warn!(%msg, "upstream rejected verification lookup");
            Err(ApiError::BadRequest(format!("upstream rejected: {msg}")))
        }
        Err(WaitlistError::Upstream(msg)) => {
            tracing::error!(%msg, "waitlist verification upstream failure");
            Err(ApiError::ServiceUnavailable(
                "waitlist upstream temporarily unavailable".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;

    #[tokio::test]
    async fn rejects_invalid_email_via_route() {
        let state = Arc::new(AppState::new_for_tests());
        let r = submit_waitlist(
            State(Arc::clone(&state)),
            Json(WaitlistSubmission {
                email: "not-an-email".into(),
                source: None,
                referral_link: None,
            }),
        )
        .await;
        match r {
            Err(ApiError::BadRequest(msg)) => assert!(msg.contains("email")),
            other => panic!("expected BadRequest, got {other:?}"),
        }
    }
}
