use crate::{ports::notifier::Notifier, App};
use axum::http::{HeaderMap, StatusCode};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::Response,
};
use tokio::{
    sync::mpsc,
    time::{timeout_at, Instant},
};
use y2k_protocol_core::{serde_json, Frame, Status};

pub async fn upgrade(
    State(app): State<App>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    let initial = match headers.get("x-gg-status") {
        None => Status::Avail,
        Some(v) => serde_json::from_value(serde_json::Value::String(
            v.to_str().map_err(|_| StatusCode::BAD_REQUEST)?.to_owned(),
        ))
        .map_err(|_| StatusCode::BAD_REQUEST)?,
    };
    Ok(ws
        .max_message_size(65536)
        .max_frame_size(65536)
        .on_upgrade(move |socket| session(app, socket, initial)))
}
impl Notifier for mpsc::Sender<Frame> {
    fn notify(&self, f: Frame) -> bool {
        self.try_send(f).is_ok()
    }
}
async fn session(app: App, mut ws: WebSocket, initial: Status) {
    let (tx, mut rx) = mpsc::channel::<Frame>(512);
    let mut actor = None;
    let mut deadline = Instant::now() + app.heartbeat;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            outgoing = rx.recv() => {
                let Some(frame) = outgoing else { break };
                let Ok(line) = frame.encode() else { break };
                let send = ws.send(Message::Text(line.into()));
                if !matches!(timeout_at(deadline, send).await, Ok(Ok(()))) { break; }
            }
            msg = ws.recv() => {
                if Instant::now() >= deadline { break; }
                let frame = match msg {
                    Some(Ok(Message::Text(s))) => Frame::decode(&s).map_err(|e| e.to_string()),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Binary(_))) => Err("text frames only".into()),
                    _ => break,
                };
                let result = match (actor, frame) {
                    (_, Err(e)) => Err(e),
                    (None, Ok(f)) => {
                        let sink = tx.clone();
                        match app.run(move |b| b.login(f, Box::new(sink),initial)).await {
                            Some(Ok(id)) => {
                                actor = Some(id);
                                deadline = Instant::now() + app.heartbeat;
                                Ok(())
                            }
                            Some(Err(e)) => Err(e),
                            None => break,
                        }
                    }
                    (Some(id), Ok(f)) => {
                        if matches!(f, Frame::Ping { .. }) {
                            deadline = Instant::now() + app.heartbeat;
                        }
                        let Some(r) = app.run(move |b| b.handle(id, f)).await else { break };
                        r
                    }
                };
                if let Err(reason) = result {
                    if tx.try_send(Frame::Error { reason }).is_err() { break; }
                }
            }
        }
    }
    if let Some(id) = actor {
        app.run(move |b| b.logout(id)).await;
    }
}
