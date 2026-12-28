//! Real webhook, broker, SQLite and local transports. No external messages.
use futures_util::{SinkExt, StreamExt};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use tokio_tungstenite::{
    accept_async, connect_async,
    tungstenite::{client::IntoClientRequest, Message},
};
use y2k_protocol::{
    adapters::{
        channel::{self, Channel},
        gg_hook,
    },
    domain::gadu::Route,
    ports::gg::{Gateway, Operation},
    services::{gg_service::Bridge, harnesses::Session},
    App,
};
use y2k_protocol_core::{json, serde_json, Status, Value};

struct MockGG(mpsc::Sender<String>);
impl Gateway for MockGG {
    fn route(&self) -> Route {
        Route {
            owner: 456,
            bot: 123,
        }
    }
    fn configured(&self) -> bool {
        true
    }
    fn check(&self) -> Operation<'_> {
        panic!("unexpected check")
    }
    fn status<'a>(&'a self, _: Status, _: &'a str) -> Operation<'a> {
        panic!("unexpected status")
    }
    fn send<'a>(&'a self, text: &'a str) -> Operation<'a> {
        Box::pin(async move {
            self.0
                .send(text.to_string())
                .await
                .map_err(|_| "closed".into())
        })
    }
}
async fn serve(app: axum::Router) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    addr.to_string()
}
async fn setup() -> (Bridge, mpsc::Receiver<String>, String) {
    y2k_protocol::adapters::init_https();
    let (tx, rx) = mpsc::channel(10);
    let b = Bridge::attach(
        App::open(":memory:", Duration::from_secs(30)).unwrap(),
        MockGG(tx),
    )
    .await
    .unwrap();
    let url = serve(gg_hook::router(
        b.clone(),
        "test".into(),
        "192.0.2.1".parse().unwrap(),
    ))
    .await;
    (b, rx, url)
}
async fn ask(addr: &str, from: u32, text: &str) -> String {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
        .post(format!("http://{addr}/gg/test?from={from}&to=123"))
        .header("X-Real-IP", "192.0.2.1")
        .body(text.to_owned())
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap()
}
async fn recv<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    s: &mut tokio_tungstenite::WebSocketStream<S>,
) -> Value {
    let msg = timeout(Duration::from_secs(3), s.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(msg.to_text().unwrap()).unwrap()
}
fn frame(v: Value) -> Message {
    Message::Text(v.to_string().into())
}
#[tokio::test]
async fn claude_push_scope_dedup_and_presence() {
    let (b, mut out, hook) = setup().await;
    let c = Arc::new(Channel::new("channel-token".into(), "/project".into()));
    b.register_sessions(vec![Session::new(
        "Ania".into(),
        "Claude Code",
        "sonnet".into(),
        c.clone(),
        3,
    )])
    .await
    .unwrap();
    let addr = serve(channel::router(b.clone(), vec![c])).await;
    assert!(ask(&hook, 456, "@Ania test").await.contains("offline"));
    let socket = |key: &str, cwd: &str| {
        let mut req = format!("ws://{addr}/channel")
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert("authorization", format!("Bearer {key}").parse().unwrap());
        req.headers_mut()
            .insert("x-y2k-workspace", cwd.parse().unwrap());
        connect_async(req)
    };
    assert!(socket("other", "/project").await.is_err());
    assert!(socket("channel-token", "/elsewhere").await.is_err());
    let (mut client, _) = socket("channel-token", "/project").await.unwrap();
    client.send(frame(json!({"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2025-11-25"},"id":1}))).await.unwrap();
    assert!(
        recv(&mut client).await["result"]["capabilities"]["experimental"]["claude/channel"]
            .is_object()
    );
    client
        .send(frame(
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        ))
        .await
        .unwrap();
    client
        .send(frame(json!({"jsonrpc":"2.0","method":"tools/list","id":2})))
        .await
        .unwrap();
    let tools = recv(&mut client).await;
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 1);
    assert_eq!(tools["result"]["tools"][0]["name"], "reply");
    assert_eq!(b.summary().await.unwrap()["sessions"][0]["status"], "AVAIL");
    assert_eq!(ask(&hook, 456, "/boty").await, "@Ania");
    assert_eq!(ask(&hook, 888, "@Ania obcy").await, "");
    assert!(ask(&hook, 456, "@ania sprawdź testy")
        .await
        .contains("Claude Code"));
    let event = recv(&mut client).await;
    assert_eq!(event["method"], "notifications/claude/channel");
    assert_eq!(event["params"]["content"], "sprawdź testy");
    assert!(ask(&hook, 456, "@Ania kolejna").await.contains("nadal"));
    let s = b.summary().await.unwrap();
    assert_eq!(s["sessions"][0]["status"], "BUSY");
    assert!(!s.to_string().contains("sprawdź") && !s.to_string().contains("/project"));
    let id = event["params"]["meta"]["request_id"].as_str().unwrap();
    for (req, err) in [("bad", true), (id, false), (id, true)] {
        client.send(frame(json!({"jsonrpc":"2.0","method":"tools/call","id":3,"params":{"name":"reply","arguments":{"request_id":req,"text":"Gotowe"}}}))).await.unwrap();
        assert_eq!(recv(&mut client).await["result"]["isError"], err);
    }
    assert_eq!(
        timeout(Duration::from_secs(2), out.recv())
            .await
            .unwrap()
            .unwrap(),
        "[Ania] Gotowe"
    );
    assert!(out.try_recv().is_err());
    assert!(b.inbox(0, 0).await.unwrap().is_empty());
    client.close(None).await.unwrap();
    timeout(Duration::from_secs(2), async {
        while b.summary().await.unwrap()["sessions"][0]["status"] != "NOT_AVAIL" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

const THREAD: &str = "01234567-89ab-4cde-8101-234567890123";
#[tokio::test]
async fn codex_uses_only_bound_thread_and_final_answer() {
    use y2k_protocol::adapters::harness_config;
    let (b, mut out, hook) = setup().await;
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "y2k-test-{}-{}",
        std::process::id(),
        y2k_protocol_sdk::timestamp()
    ));
    std::fs::create_dir(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let token = dir.join("token");
    std::fs::write(&token, "x".repeat(48)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let file = dir.join("test.json");
    let config = |server: String| json!([{"name":"Łukasz","harness":"codex","model":"test-model","thread":THREAD,"workspace":dir,"server":server,"token_file":token}]);
    std::fs::write(&file, config("192.0.2.3:88".into()).to_string()).unwrap();
    assert!(harness_config::load(file.to_str().unwrap(), 5).is_err());
    std::fs::write(&file, config(addr.to_string()).to_string()).unwrap();
    let registry = harness_config::load(file.to_str().unwrap(), 5).unwrap();
    b.register_sessions(registry.sessions).await.unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let peer = tokio::spawn(async move {
        for case in 0..4 {
            let (tcp, _) = server.accept().await.unwrap();
            let mut socket = accept_async(tcp).await.unwrap();
            assert_eq!(recv(&mut socket).await["method"], "initialize");
            socket
                .send(frame(json!({"id":1,"result":{}})))
                .await
                .unwrap();
            assert_eq!(recv(&mut socket).await["method"], "initialized");
            let resume = recv(&mut socket).await;
            assert_eq!(resume["method"], "thread/resume");
            assert_eq!(resume["params"]["threadId"], THREAD);
            let mut result = json!({"cwd":dir,"approvalPolicy":"on-request","sandbox":{"type":"readOnly"},"thread":{"id":THREAD,"cwd":dir,"status":{"type":"idle"}}});
            match case {
                0 => result["thread"]["cwd"] = json!("/other"),
                1 => result["thread"]["status"]["type"] = json!("active"),
                2 => result["sandbox"]["type"] = json!("dangerFullAccess"),
                _ => {}
            }
            socket
                .send(frame(json!({"id":2,"result":result})))
                .await
                .unwrap();
            if case != 3 {
                assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
                continue;
            }
            let turn = recv(&mut socket).await;
            assert_eq!(turn["method"], "turn/start");
            assert_eq!(turn["params"]["model"], "test-model");
            assert_eq!(turn["params"]["input"][0]["text"], "test 3");
            socket
                .send(frame(json!({"id":3,"result":{"turn":{"id":"turn-1"}}})))
                .await
                .unwrap();
            for (thread, id, phase, text) in [
                (THREAD, "turn-1", "final_answer", "Gotowe"),
                ("other", "turn-1", "final_answer", "secret"),
                (THREAD, "turn-2", "final_answer", "other"),
                (THREAD, "turn-1", "commentary", "private"),
            ] {
                socket.send(frame(json!({"method":"item/completed","params":{"threadId":thread,"turnId":id,"item":{"type":"agentMessage","phase":phase,"text":text}}}))).await.unwrap()
            }
            socket.send(frame(json!({"method":"turn/completed","params":{"threadId":THREAD,"turn":{"id":"turn-1","status":"completed"}}}))).await.unwrap();
        }
    });
    for (case, expected) in ["katalog", "wolny", "sandbox", "[Łukasz] Gotowe"]
        .iter()
        .enumerate()
    {
        assert!(ask(&hook, 456, &format!("@łukasz test {case}"))
            .await
            .contains("Codex"));
        let reply = timeout(Duration::from_secs(3), out.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(reply.contains(expected), "{reply}");
    }
    timeout(Duration::from_secs(3), peer)
        .await
        .unwrap()
        .unwrap();
    assert!(b.inbox(0, 0).await.unwrap().is_empty());
}
