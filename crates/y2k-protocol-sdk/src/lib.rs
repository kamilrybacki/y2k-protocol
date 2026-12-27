//! Async GGAP client. Login completes only after the broker confirms presence.
use futures_util::{SinkExt, StreamExt};
use std::{
    io,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::TcpStream,
    sync::mpsc,
    time::{sleep, timeout, Instant},
};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
pub use y2k_protocol_core::{json, Frame, Op, Status};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const IO_LIMIT: Duration = Duration::from_secs(8);
pub fn timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[derive(Clone, Debug)]
pub struct Options {
    pub heartbeat: Option<Duration>,
    pub reconnect: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            heartbeat: Some(Duration::from_secs(10)),
            reconnect: true,
        }
    }
}

pub struct Client {
    pub uin: u32,
    tx: mpsc::Sender<Frame>,
    rx: mpsc::Receiver<Frame>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Client {
    pub async fn connect(url: &str, login: Frame) -> io::Result<Self> {
        Self::with_options(url, login, Options::default()).await
    }
    pub async fn with_options(url: &str, login: Frame, options: Options) -> io::Result<Self> {
        Self::with_status(url, login, options, Status::Avail).await
    }
    /// Negotiate presence at upgrade, before any status broadcast or DND flush.
    pub async fn with_status(
        url: &str,
        login: Frame,
        options: Options,
        initial: Status,
    ) -> io::Result<Self> {
        let Frame::Login { uin, .. } = login else {
            return Err(io::Error::other("expected GG_LOGIN"));
        };
        if options.heartbeat == Some(Duration::ZERO) {
            return Err(io::Error::other("zero heartbeat interval"));
        }
        let (socket, ack) = open(url, &login, initial).await?;
        let (tx, outgoing) = mpsc::channel(128);
        let (incoming, rx) = mpsc::channel(512);
        incoming.try_send(ack.clone()).map_err(io::Error::other)?;
        let task = tokio::spawn(drive(
            url.to_owned(),
            login,
            options,
            (socket, ack),
            outgoing,
            incoming,
        ));
        Ok(Self { uin, tx, rx, task })
    }
    /// Queue a frame. Delivery is not replayed after a failed socket write.
    pub async fn send(&self, f: Frame) -> io::Result<()> {
        f.validate().map_err(io::Error::other)?;
        self.tx.send(f).await.map_err(io::Error::other)
    }
    pub async fn recv(&mut self) -> Option<Frame> {
        self.rx.recv().await
    }
    pub async fn status(&self, status: Status, desc: impl Into<String>) -> io::Result<()> {
        self.send(Frame::Status {
            uin: self.uin,
            status,
            desc: desc.into(),
        })
        .await
    }
    pub async fn dm(&self, to: u32, text: impl Into<String>) -> io::Result<()> {
        self.send(Frame::Msg {
            from: self.uin,
            to_uin: Some(to),
            conf_id: None,
            text: text.into(),
            artifacts: vec![],
            ts: timestamp(),
        })
        .await
    }
    pub async fn claim(&self, club: &str, id: &str) -> io::Result<()> {
        self.send(Frame::ClubClaim {
            club: club.into(),
            task_id: id.into(),
            uin: self.uin,
        })
        .await
    }
}
async fn write(ws: &mut Socket, f: &Frame) -> io::Result<()> {
    let msg = Message::text(f.encode().map_err(io::Error::other)?);
    timeout(IO_LIMIT, ws.send(msg))
        .await?
        .map_err(io::Error::other)
}
async fn read(ws: &mut Socket) -> io::Result<Frame> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(t))) => return Frame::decode(&t).map_err(io::Error::other),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
            Some(Err(e)) => return Err(io::Error::other(e)),
            _ => return Err(io::Error::other("socket closed")),
        }
    }
}
async fn open(url: &str, login: &Frame, initial: Status) -> io::Result<(Socket, Frame)> {
    timeout(IO_LIMIT, async {
        let mut req = url.into_client_request().map_err(io::Error::other)?;
        let value = json!(initial);
        let wire = value
            .as_str()
            .ok_or_else(|| io::Error::other("invalid status"))?;
        req.headers_mut()
            .insert("x-gg-status", wire.parse().map_err(io::Error::other)?);
        let (mut ws, _) = connect_async(req).await.map_err(io::Error::other)?;
        write(&mut ws, login).await?;
        match read(&mut ws).await? {
            ack @ Frame::Status { .. } => Ok((ws, ack)),
            Frame::Error { reason } => Err(io::Error::other(reason)),
            _ => Err(io::Error::other("missing login acknowledgement")),
        }
    })
    .await?
}
async fn drive(
    url: String,
    login: Frame,
    options: Options,
    (mut ws, mut last_status): (Socket, Frame),
    mut tx: mpsc::Receiver<Frame>,
    rx: mpsc::Sender<Frame>,
) {
    let Frame::Login { uin, .. } = login else {
        return;
    };

    loop {
        let period = options.heartbeat.unwrap_or(Duration::from_secs(30));
        let mut tick = tokio::time::interval_at(Instant::now() + period, period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut unanswered = 0;
        loop {
            tokio::select! {
                _ = tick.tick(), if options.heartbeat.is_some() => {
                    // A late pong must not tear down a healthy socket.
                    if unanswered >= 3 || write(&mut ws, &Frame::Ping { ts: timestamp() }).await.is_err() {
                        break;
                    }
                    unanswered += 1;
                }
                msg = tx.recv() => {
                    let Some(f) = msg else { return };
                    if write(&mut ws, &f).await.is_err() { break; }
                }
                msg = read(&mut ws) => {
                    let Ok(f) = msg else { break };
                    if matches!(f, Frame::Pong { .. }) {
                        unanswered = 0;
                        continue;
                    }
                    if matches!(f, Frame::Status { uin: id, .. } if id == uin) {
                        last_status = f.clone();
                    }
                    if rx.try_send(f).is_err() { return; }
                }
            }
        }
        if !options.reconnect {
            return;
        }
        drop(ws);
        let mut delay = Duration::from_millis(100);
        loop {
            tracing::debug!(uin, ?delay, "reconnecting");
            sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(5));
            let Frame::Status { status, .. } = last_status else {
                return;
            };
            if let Ok((mut next, ack)) = open(&url, &login, status).await {
                if ack != last_status && write(&mut next, &last_status).await.is_err() {
                    continue;
                }
                if rx.try_send(ack).is_err() {
                    return;
                }
                ws = next;
                break;
            }
        }
    }
}
