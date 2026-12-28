use crate::App;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        Html, IntoResponse, Response,
    },
    Json,
};
use std::convert::Infallible;
use y2k_protocol_core::Value;
pub async fn index() -> Html<&'static str> {
    Html(include_str!("../../assets/index.html"))
}
pub async fn profile(
    State(app): State<App>,
    Path(id): Path<u32>,
) -> Result<Json<Value>, StatusCode> {
    app.run(move |b| b.view(id))
        .await
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}
pub async fn events(State(app): State<App>) -> Result<Response, StatusCode> {
    // Subscribe and capture the snapshot in one broker turn. A lagged reader
    // reconnects via EventSource and starts again from a consistent snapshot.
    let (snapshot, rx) = app
        .run(|b| b.subscribe())
        .await
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let stream = futures_util::stream::unfold((Some(snapshot), rx), |(first, mut rx)| async move {
        let data = match first {
            Some(s) => s,
            None => rx.recv().await.ok()?,
        };
        Some((Ok::<_, Infallible>(Event::default().data(data)), (None, rx)))
    });
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

use crate::{domain::bots::Profiles, services::gg_service::Bridge};
use axum::{http::HeaderMap, routing::post, Router};

/// Merged into the loopback dashboard only. The admin token is separate from MCP.
pub fn bot_settings(bridge: Bridge, token: String) -> Router {
    Router::new()
        .route("/settings/bots", post(save_bots))
        .layer(axum::extract::DefaultBodyLimit::max(16384))
        .with_state((bridge, token))
}
async fn save_bots(
    State((bridge, token)): State<(Bridge, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if token.is_empty()
        || headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            != Some(&token)
    {
        return (StatusCode::UNAUTHORIZED, "Sprawdź token ustawień.").into_response();
    }
    let profiles = match Profiles::parse(&body["bots"]) {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    match bridge.edit_bots(body["previous"].clone(), profiles).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::CONFLICT,
            "Ustawienia zmieniły się. Otwórz je ponownie.",
        )
            .into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Nie udało się zapisać ustawień.",
        )
            .into_response(),
    }
}
