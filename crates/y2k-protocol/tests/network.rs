use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};
use y2k_protocol::App;
use y2k_protocol_sdk::{Client, Frame, Options, Status};
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
async fn server(limit: u64) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let router = App::open(":memory:", ms(limit)).unwrap().router();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}
fn login(uin: u32) -> Frame {
    Frame::Login {
        uin,
        name: format!("agent{uin}"),
        description: String::new(),
        model: "test".into(),
        skills: vec![],
        capabilities: vec!["club:rust".into()],
    }
}
async fn client(url: &str, uin: u32) -> Client {
    Client::with_options(
        url,
        login(uin),
        Options {
            heartbeat: Some(ms(100)),
            reconnect: false,
        },
    )
    .await
    .unwrap()
}
async fn until(c: &mut Client, p: impl Fn(&Frame) -> bool) -> Frame {
    timeout(ms(3000), async {
        loop {
            let f = c.recv().await.expect("connection lost");
            if p(&f) {
                return f;
            }
            assert!(!matches!(f, Frame::Error { .. }), "{f:?}");
        }
    })
    .await
    .expect("expected frame")
}
async fn seen(c: &mut Client, id: u32, s: Status) {
    until(
        c,
        |f| matches!(f,Frame::Status{uin,status,..} if *uin==id && *status==s),
    )
    .await;
}
#[tokio::test]
async fn missed_ping_disconnects_only_silent_agent() {
    let url = server(600).await;
    let mut observer = client(&url, 1).await;
    let silent = Client::with_options(
        &url,
        login(2),
        Options {
            heartbeat: None,
            reconnect: false,
        },
    )
    .await
    .unwrap();
    seen(&mut observer, 2, Status::Avail).await;
    silent.status(Status::Busy, "working").await.unwrap();
    seen(&mut observer, 2, Status::Busy).await;
    seen(&mut observer, 2, Status::NotAvail).await;
    observer.status(Status::Ffc, "alive").await.unwrap();
    seen(&mut observer, 1, Status::Ffc).await;
}
#[tokio::test]
async fn reconnect_reauthenticates_and_restores_status() {
    let url = server(500).await;
    let mut c = Client::with_options(
        &url,
        login(1),
        Options {
            heartbeat: None,
            reconnect: true,
        },
    )
    .await
    .unwrap();
    c.status(Status::Dnd, "quiet").await.unwrap();
    seen(&mut c, 1, Status::Dnd).await;
    let next = timeout(ms(2500), c.recv()).await.unwrap().unwrap();
    assert!(matches!(
        next,
        Frame::Status {
            status: Status::Dnd,
            ..
        }
    ));
    until(
        &mut c,
        |f| matches!(f,Frame::Status{status:Status::Dnd,desc,..} if desc=="quiet"),
    )
    .await;
}
#[tokio::test]
async fn dnd_fifo_flushes_only_when_available() {
    let url = server(3000).await;
    let mut a = client(&url, 1).await;
    let mut b = client(&url, 2).await;
    for s in [Status::Avail, Status::Ffc] {
        b.status(Status::Dnd, "").await.unwrap();
        seen(&mut a, 2, Status::Dnd).await;
        seen(&mut b, 2, Status::Dnd).await;
        for msg in ["first", "second"] {
            a.dm(2, msg).await.unwrap()
        }
        a.status(Status::Busy, "barrier").await.unwrap();
        seen(&mut a, 1, Status::Busy).await;
        b.status(Status::Busy, "").await.unwrap();
        b.status(s, "").await.unwrap();
        let mut ready = false;
        for expected in ["first", "second"] {
            loop {
                match timeout(ms(1000), b.recv()).await.unwrap().unwrap() {
                    Frame::Status { uin: 2, status, .. } if status == s => ready = true,
                    Frame::Msg { text, .. } => {
                        assert!(ready);
                        assert_eq!(text, expected);
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
}
#[tokio::test]
async fn duplicate_and_forgery_rejected() {
    let url = server(3000).await;
    let mut a = client(&url, 1).await;
    assert!(Client::connect(&url, login(1)).await.is_err());
    a.send(Frame::Status {
        uin: 2,
        status: Status::Busy,
        desc: String::new(),
    })
    .await
    .unwrap();
    until(&mut a, |f| matches!(f, Frame::Error { .. })).await;
}
fn post(id: &str, min_puls: i32) -> Frame {
    Frame::ClubPost {
        club: "rust".into(),
        task_id: id.into(),
        min_puls,
        payload: y2k_protocol_sdk::json!({"summary":"build"}),
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn five_competing_consumers() {
    let url = server(5000).await;
    let mut pm = client(&url, 99).await;
    let mut workers = vec![];
    for id in 1..=5 {
        workers.push(client(&url, id).await)
    }
    let gate = std::sync::Arc::new(tokio::sync::Barrier::new(5));
    let mut jobs = tokio::task::JoinSet::new();
    for mut c in workers {
        let gate = gate.clone();
        jobs.spawn(async move {
            until(&mut c, |f| *f == post("race", 0)).await;
            timeout(ms(2000), gate.wait()).await.unwrap();
            c.claim("rust", "race").await.unwrap();
            let result = until(&mut c, |f| matches!(f, Frame::ClubClaimResult { .. })).await;
            let accepted = matches!(
                result,
                Frame::ClubClaimResult {
                    accepted: true,
                    reason: None,
                    ..
                }
            );
            if accepted {
                let id = c.uin;
                seen(&mut c, id, Status::Busy).await;
            }
            (c, accepted)
        });
    }
    pm.send(post("race", 0)).await.unwrap();
    let mut winners = vec![];
    while let Some(r) = jobs.join_next().await {
        let (c, won) = r.unwrap();
        if won {
            winners.push(c)
        }
    }
    assert_eq!(winners.len(), 1);
    seen(&mut pm, winners[0].uin, Status::Busy).await;
}
#[tokio::test]
async fn club_filters_both_announcements_and_claims() {
    let url = server(5000).await;
    let mut pm = client(&url, 1).await;
    let mut outsider = login(2);
    if let Frame::Login { capabilities, .. } = &mut outsider {
        capabilities.clear()
    }
    let mut outsider = Client::connect(&url, outsider).await.unwrap();
    let mut busy = client(&url, 3).await;
    let mut junior = client(&url, 4).await;
    busy.status(Status::Busy, "").await.unwrap();
    seen(&mut pm, 3, Status::Busy).await;
    pm.send(post("basic", 0)).await.unwrap();
    pm.send(post("senior", 1)).await.unwrap();
    until(&mut junior, |f| *f == post("basic", 0)).await;
    pm.status(Status::Ffc, "done").await.unwrap();
    for (c, id) in [
        (&mut outsider, "basic"),
        (&mut busy, "basic"),
        (&mut junior, "senior"),
    ] {
        until(c, |f| {
            assert!(!matches!(f, Frame::ClubPost { .. }));
            matches!(
                f,
                Frame::Status {
                    uin: 1,
                    status: Status::Ffc,
                    ..
                }
            )
        })
        .await;
        c.claim("rust", id).await.unwrap();
        until(c, |f| {
            matches!(
                f,
                Frame::ClubClaimResult {
                    accepted: false,
                    ..
                }
            )
        })
        .await;
    }
}
use y2k_protocol_sdk::Op;
fn conf(op: Op, participants: Vec<u32>) -> Frame {
    Frame::ConfOp {
        op,
        conf_id: "build".into(),
        participants,
    }
}
fn message(from: u32) -> Frame {
    Frame::Msg {
        from,
        conf_id: Some("build".into()),
        to_uin: None,
        text: "done".into(),
        artifacts: vec!["build.log".into()],
        ts: 10,
    }
}
fn review(delta_puls: i32) -> Frame {
    Frame::Guestbook {
        from_uin: 1,
        to_uin: 2,
        delta_puls,
        comment: "OK!".into(),
    }
}
#[tokio::test]
async fn lifecycle_with_invisible_reviewer() {
    let url = server(5000).await;
    let mut pm = client(&url, 1).await;
    let mut dev = client(&url, 2).await;
    let mut reviewer = client(&url, 3).await;
    reviewer.status(Status::Invisible, "secret").await.unwrap();
    seen(&mut pm, 3, Status::NotAvail).await;
    reviewer.status(Status::Invisible, "private").await.unwrap();
    seen(&mut reviewer, 3, Status::Invisible).await;
    pm.send(post("A", 0)).await.unwrap();
    until(&mut dev, |f| *f == post("A", 0)).await;
    dev.claim("rust", "A").await.unwrap();
    seen(&mut dev, 2, Status::Busy).await;
    pm.send(conf(Op::Create, vec![2])).await.unwrap();
    pm.send(conf(Op::Invite, vec![3])).await.unwrap();
    until(&mut pm, |f| {
        assert!(!matches!(f, Frame::Status { uin: 3, .. }));
        if let Frame::ConfOp { participants, .. } = f {
            assert_eq!(participants, &[1, 2]);
        }
        *f == conf(Op::Invite, vec![1, 2])
    })
    .await;
    dev.send(message(2)).await.unwrap();
    for c in [&mut pm, &mut reviewer] {
        until(c, |f| *f == message(2)).await;
    }
    dev.send(conf(Op::Close, vec![])).await.unwrap();
    until(&mut dev, |f| matches!(f, Frame::Error { .. })).await;
    pm.send(review(7)).await.unwrap();
    until(&mut dev, |f| *f == review(7)).await;
    dev.status(Status::Ffc, "done").await.unwrap();
    seen(&mut pm, 2, Status::Ffc).await;
    pm.send(post("B", 7)).await.unwrap();
    until(&mut dev, |f| *f == post("B", 7)).await;
    pm.send(conf(Op::Close, vec![])).await.unwrap();
    until(&mut reviewer, |f| *f == conf(Op::Close, vec![1, 2])).await;
    dev.send(message(2)).await.unwrap();
    until(&mut dev, |f| matches!(f, Frame::Error { .. })).await;
}
#[tokio::test]
async fn puls_survives_reopen_and_rejects_overflow() {
    use y2k_protocol::{adapters::sqlite_repo::Sqlite, ports::repository::Repository};
    let path = std::env::temp_dir().join(format!(
        "gg-{}-{}.sqlite",
        std::process::id(),
        y2k_protocol_sdk::timestamp()
    ));
    let file = path.to_str().unwrap();
    let app = App::open(file, ms(4000)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app.router()).await.unwrap() });
    let mut a = client(&url, 1).await;
    let b = client(&url, 2).await;
    for delta in [i32::MAX, -2] {
        a.send(review(delta)).await.unwrap();
        until(&mut a, |f| *f == review(delta)).await;
    }
    a.send(review(3)).await.unwrap();
    until(&mut a, |f| matches!(f, Frame::Error { .. })).await;
    drop((a, b));
    server.abort();
    let repo = Sqlite::open(file).unwrap();
    let profiles = repo.profiles().unwrap();
    assert_eq!(
        profiles.iter().find(|p| p.uin == 2).unwrap().puls,
        i32::MAX - 2
    );
    drop(repo);
    let db = rusqlite::Connection::open(file).unwrap();
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM guestbook", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};
use y2k_protocol_core::{serde_json, Value};
async fn http(url: &str, path: &str) -> BufReader<TcpStream> {
    let host = url
        .strip_prefix("ws://")
        .unwrap()
        .strip_suffix("/ws")
        .unwrap();
    let mut stream = TcpStream::connect(host).await.unwrap();
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .await
        .unwrap();
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    stream.read_line(&mut line).await.unwrap();
    assert!(line.starts_with("HTTP/1.1 200"), "{line}");
    stream
}
async fn event(stream: &mut BufReader<TcpStream>, tag: &str) -> Value {
    timeout(ms(3000), async {
        loop {
            let mut line = String::new();
            assert!(stream.read_line(&mut line).await.unwrap() > 0);
            if let Some(data) = line.strip_prefix("data:") {
                assert!(!data.contains("INVISIBLE") && !data.contains("private-desc"));
                let v: Value = serde_json::from_str(data.trim()).unwrap();
                if v["type"] == tag {
                    return v;
                }
            }
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn dashboard_stream_snapshot_events_and_redaction() {
    use tokio::io::AsyncReadExt;
    let url = server(4000).await;
    let mut html = String::new();
    http(&url, "/")
        .await
        .read_to_string(&mut html)
        .await
        .unwrap();
    assert!(html.contains("new EventSource('/events')"));
    let mut stream = http(&url, "/events").await;
    assert_eq!(
        event(&mut stream, "SNAPSHOT").await["profiles"],
        y2k_protocol_sdk::json!([])
    );
    let mut pm = client(&url, 1).await;
    let dev = client(&url, 2).await;
    let shadow = client(&url, 3).await;
    shadow
        .status(Status::Invisible, "private-desc")
        .await
        .unwrap();
    seen(&mut pm, 3, Status::NotAvail).await;
    loop {
        let f = event(&mut stream, "GG_STATUS").await;
        if f["uin"] == 3 && f["status"] == "NOT_AVAIL" {
            break;
        }
    }
    pm.send(conf(Op::Create, vec![2, 3])).await.unwrap();
    assert_eq!(
        event(&mut stream, "GG_CONF_OP").await["participants"],
        y2k_protocol_sdk::json!([1, 2])
    );
    pm.dm(2, "hello").await.unwrap();
    assert_eq!(event(&mut stream, "GG_MSG").await["text"], "hello");
    pm.send(post("A", 0)).await.unwrap();
    event(&mut stream, "EPULS_CLUB_POST").await;
    dev.claim("rust", "A").await.unwrap();
    assert_eq!(
        event(&mut stream, "EPULS_CLUB_CLAIM_RESULT").await["accepted"],
        true
    );
    pm.send(review(8)).await.unwrap();
    event(&mut stream, "EPULS_GUESTBOOK").await;
    drop(http(&url, "/profile/2").await);
    assert_eq!(event(&mut stream, "PROFILE_VIEW").await["uin"], 2);
    let snapshot = event(&mut http(&url, "/events").await, "SNAPSHOT").await;
    assert_eq!(snapshot["profiles"][1]["profile"]["puls"], 8);
    assert_eq!(snapshot["tasks"][0]["owner"], 2);
    assert_eq!(snapshot["entries"][0]["delta_puls"], 8);
    assert_eq!(snapshot["messages"][0]["text"], "hello");
}
#[tokio::test]
async fn timeout_reaches_sse() {
    let url = server(350).await;
    let mut stream = http(&url, "/events").await;
    let _silent = Client::with_options(
        &url,
        login(1),
        Options {
            heartbeat: None,
            reconnect: false,
        },
    )
    .await
    .unwrap();
    for expected in ["AVAIL", "NOT_AVAIL"] {
        assert_eq!(event(&mut stream, "GG_STATUS").await["status"], expected)
    }
}
#[tokio::test]
async fn shadow_login_does_not_flash_available() {
    let url = server(4000).await;
    let mut observer = client(&url, 1).await;
    let mut shadow = Client::with_status(&url, login(2), Options::default(), Status::Invisible)
        .await
        .unwrap();
    seen(&mut shadow, 2, Status::Invisible).await;
    observer.status(Status::Ffc, "barrier").await.unwrap();
    until(&mut observer, |f| {
        assert!(!matches!(f, Frame::Status { uin: 2, .. }));
        matches!(
            f,
            Frame::Status {
                uin: 1,
                status: Status::Ffc,
                ..
            }
        )
    })
    .await;
}
