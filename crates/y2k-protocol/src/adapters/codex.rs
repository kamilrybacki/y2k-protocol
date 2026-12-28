//! One connection per owner turn to the same local Codex app-server as the TUI.
use crate::ports::gg::Harness;
use futures_util::{future::BoxFuture, SinkExt, StreamExt};
use std::net::SocketAddr;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    client_async,
    tungstenite::{client::IntoClientRequest, Message},
    WebSocketStream,
};
use y2k_protocol_core::{json, serde_json, Value};

pub(super) type Socket = WebSocketStream<TcpStream>;
type Result<T> = std::result::Result<T, &'static str>;
const LOST: &str = "Utracono połączenie. Sprawdź stan zadania w terminalu przed ponowieniem.";
const FAILED: &str = "Sesja Codexa nie przyjęła zadania. Sprawdź terminal.";
pub(super) async fn connect(
    addr: SocketAddr,
    path: &str,
    key: &str,
    workspace: Option<&str>,
) -> Result<Socket> {
    if !addr.ip().is_loopback() {
        return Err("Expected local server");
    }
    let mut request = format!("ws://{addr}{path}")
        .into_client_request()
        .map_err(|_| FAILED)?;
    let mut auth = format!("Bearer {key}")
        .parse::<tokio_tungstenite::tungstenite::http::HeaderValue>()
        .map_err(|_| FAILED)?;
    auth.set_sensitive(true);
    if let Some(path) = workspace {
        request.headers_mut().insert(
            "x-y2k-workspace",
            path.as_bytes().try_into().map_err(|_| FAILED)?,
        );
    }
    request.headers_mut().insert("authorization", auth);
    // No HTTP proxy, redirects or DNS lookups for local bearer credentials.
    let tcp = TcpStream::connect(addr).await.map_err(|_| FAILED)?;
    Ok(client_async(request, tcp).await.map_err(|_| FAILED)?.0)
}
async fn send(socket: &mut Socket, data: Value) -> Result<()> {
    socket
        .send(Message::Text(data.to_string().into()))
        .await
        .map_err(|_| LOST)
}
async fn read(socket: &mut Socket) -> Result<Value> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(s))) => return serde_json::from_str(&s).map_err(|_| LOST),
            Some(Ok(Message::Pong(_) | Message::Ping(_))) => continue,
            _ => return Err(LOST),
        }
    }
}
async fn rpc(socket: &mut Socket, id: u32, method: &str, params: Value) -> Result<Value> {
    send(socket, json!({"method":method,"id":id,"params":params})).await?;
    loop {
        let mut f = read(socket).await?;
        if f["id"] == id && f.get("method").is_none() {
            if !f["result"].is_object() {
                return Err(FAILED);
            }
            return Ok(f["result"].take());
        }
    }
}
pub struct Codex {
    pub(super) addr: SocketAddr,
    pub(super) token: String,
    pub(super) thread: String,
    pub(super) workspace: String,
    pub(super) model: String,
}
impl Codex {
    async fn start(&self, prompt: &str) -> Result<(Socket, String)> {
        let mut ws = connect(self.addr, "/", &self.token, None).await?;
        rpc(&mut ws,1,"initialize",json!({"clientInfo":{"name":"y2k_protocol","title":"GG","version":env!("CARGO_PKG_VERSION")}})).await?;
        send(&mut ws, json!({"method":"initialized","params":{}})).await?;
        let info = rpc(
            &mut ws,
            2,
            "thread/resume",
            json!({"threadId":self.thread,"excludeTurns":true}),
        )
        .await?;
        let thread = &info["thread"];
        if thread["id"] != self.thread
            || info["cwd"] != self.workspace
            || thread["cwd"] != self.workspace
        {
            return Err("Inny wątek lub katalog roboczy. Sprawdź konfigurację.");
        }
        if !matches!(
            info["sandbox"]["type"].as_str(),
            Some("readOnly" | "workspaceWrite")
        ) || !matches!(
            info["approvalPolicy"].as_str(),
            Some("on-request" | "untrusted")
        ) {
            return Err("Sprawdź sandbox i zasady akceptacji w sesji Codexa.");
        }
        if thread["status"]["type"] != "idle" {
            return Err("Wątek nie jest wolny. Sprawdź terminal.");
        }
        let started = rpc(
            &mut ws,
            3,
            "turn/start",
            json!({"threadId":self.thread,"model":self.model,
            "input":[{"type":"text","text":prompt,"text_elements":[]}]}),
        )
        .await?;
        let id = started["turn"]["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(LOST)?;
        Ok((ws, id.to_owned()))
    }
    async fn answer(&self, prompt: &str) -> Result<String> {
        let (mut socket, id) =
            tokio::time::timeout(std::time::Duration::from_secs(30), self.start(prompt))
                .await
                .map_err(|_| LOST)??;
        let mut answer = None;
        loop {
            let frame = read(&mut socket).await?;
            let p = &frame["params"];
            // Leave approval requests to the interactive client. Never replay a
            // different turn's messages, tool output, commentary or reasoning.
            if p["threadId"] != self.thread || frame.get("id").is_some() {
                continue;
            }
            match frame["method"].as_str() {
                Some("item/completed") if p["turnId"] == id => {
                    let item = &p["item"];
                    if item["type"] == "agentMessage" && item["phase"] == "final_answer" {
                        answer = item["text"]
                            .as_str()
                            .filter(|s| !s.trim().is_empty() && !s.contains('\0'))
                            .map(str::to_owned);
                    }
                }
                Some("turn/completed") if p["turn"]["id"] == id => {
                    if p["turn"]["status"] != "completed" {
                        return Err("Praca przerwana. Sprawdź terminal Codexa.");
                    }
                    return answer.ok_or("Brak końcowej odpowiedzi. Sprawdź terminal Codexa.");
                }
                _ => {}
            }
        }
    }
}
impl Harness for Codex {
    fn run<'a>(&'a self, prompt: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(self.answer(prompt))
    }
    fn availability(&self) -> &'static str {
        "ON_DEMAND"
    }
}
