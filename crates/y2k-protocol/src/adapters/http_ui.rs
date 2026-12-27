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
