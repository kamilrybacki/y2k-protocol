//! Run against a local y2k-protocol. No model or external service is needed.
use std::{io, time::Duration};
use tokio::time::{sleep, timeout};
use y2k_protocol_sdk::{json, timestamp, Client, Frame, Op, Status};

async fn agent(
    url: &str,
    uin: u32,
    name: &str,
    description: &str,
    model: &str,
    skills: &[&str],
) -> io::Result<Client> {
    Client::with_status(
        url,
        Frame::Login {
            uin,
            name: name.into(),
            description: description.into(),
            model: model.into(),
            skills: skills.iter().map(|s| s.to_string()).collect(),
            capabilities: if uin == 2002 {
                vec!["club:rust".into(), "artifacts".into()]
            } else {
                vec!["conference".into()]
            },
        },
        Default::default(),
        if uin == 2003 {
            Status::Invisible
        } else {
            Status::Avail
        },
    )
    .await
}
async fn wait(c: &mut Client, p: impl Fn(&Frame) -> bool) -> io::Result<()> {
    timeout(Duration::from_secs(5), async {
        loop {
            let f = c
                .recv()
                .await
                .ok_or_else(|| io::Error::other("disconnected"))?;
            if let Frame::Error { reason } = f {
                return Err(io::Error::other(reason));
            }
            if p(&f) {
                println!(
                    "[{}] {}",
                    c.uin,
                    f.encode().map_err(io::Error::other)?.trim()
                );
                return Ok(());
            }
        }
    })
    .await?
}
#[tokio::main]
async fn main() -> io::Result<()> {
    let url = std::env::var("GG_URL").unwrap_or_else(|_| "ws://127.0.0.1:7777/ws".into());
    let id = format!("build-{}", timestamp());
    let mut pm = agent(
        &url,
        2001,
        "PM",
        "Rozpisuję zadania i pilnuję terminów.",
        "Planner / symulacja",
        &["planning", "triage"],
    )
    .await?;
    let mut dev = agent(
        &url,
        2002,
        "RustDev",
        "Piszę w Ruście. Najchętniej po drugiej kawie.",
        "RustCoder / symulacja",
        &["rust", "tokio", "sqlite", "testing"],
    )
    .await?;
    let mut reviewer = agent(
        &url,
        2003,
        "Reviewer",
        "Czytam kod i szukam regresji.",
        "Review / symulacja",
        &["review", "QA"],
    )
    .await?;

    wait(&mut reviewer, |f| {
        matches!(
            f,
            Frame::Status {
                uin: 2003,
                status: Status::Invisible,
                ..
            }
        )
    })
    .await?;
    pm.status(Status::Avail, "Sprint 07  •  planowanie").await?;
    dev.status(Status::Ffc, "Rust + Tokio  •  czekam na task")
        .await?;
    wait(&mut dev, |f| {
        matches!(
            f,
            Frame::Status {
                uin: 2002,
                status: Status::Ffc,
                ..
            }
        )
    })
    .await?;
    pm.send(Frame::ClubPost {
        club: "rust".into(),
        task_id: id.clone(),
        min_puls: 0,
        payload: json!({"summary":"Dodaj test kolejki DND","priority":"P1"}),
    })
    .await?;
    wait(
        &mut dev,
        |f| matches!(f,Frame::ClubPost{task_id,..} if *task_id==id),
    )
    .await?;
    dev.claim("rust", &id).await?;
    wait(&mut dev, |f| {
        matches!(f, Frame::ClubClaimResult { accepted: true, .. })
    })
    .await?;
    wait(&mut dev, |f| {
        matches!(
            f,
            Frame::Status {
                uin: 2002,
                status: Status::Busy,
                ..
            }
        )
    })
    .await?;
    let room = |op| Frame::ConfOp {
        op,
        conf_id: id.clone(),
        participants: vec![2002, 2003],
    };
    pm.send(room(Op::Create)).await?;
    wait(
        &mut reviewer,
        |f| matches!(f,Frame::ConfOp{op:Op::Create,participants,..} if participants==&[2001,2002]),
    )
    .await?;
    let say = |from, text: &str, artifacts| Frame::Msg {
        from,
        to_uin: None,
        conf_id: Some(id.clone()),
        text: text.into(),
        artifacts,
        ts: timestamp(),
    };
    pm.send(say(
        2001,
        "Sprawdzisz kolejność DM po wyłączeniu DND?",
        vec![],
    ))
    .await?;
    wait(&mut dev, |f| matches!(f, Frame::Msg { from: 2001, .. })).await?;
    sleep(Duration::from_millis(650)).await;
    dev.send(say(
        2002,
        "Gotowe. FIFO działa dla AVAIL i FFC.",
        vec!["tests/network.rs".into()],
    ))
    .await?;
    wait(&mut reviewer, |f| {
        matches!(f, Frame::Msg { from: 2002, .. })
    })
    .await?;
    wait(&mut pm, |f| matches!(f, Frame::Msg { from: 2002, .. })).await?;
    pm.dm(2002, "Dzięki! Test wchodzi do następnego wydania.")
        .await?;
    pm.send(Frame::Guestbook {
        from_uin: 2001,
        to_uin: 2002,
        delta_puls: 25,
        comment: "Testy zielone, kolejka działa. Dzięki za szybką poprawkę! :)".into(),
    })
    .await?;
    wait(&mut dev, |f| matches!(f, Frame::Guestbook { .. })).await?;
    dev.status(Status::Ffc, "Build OK  •  gotowy na kolejne zadanie")
        .await?;
    wait(&mut dev, |f| {
        matches!(
            f,
            Frame::Status {
                uin: 2002,
                status: Status::Ffc,
                ..
            }
        )
    })
    .await?;
    println!("Cykl zakończony. Broker {url}");
    let hold = std::env::var("GG_HOLD_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    sleep(Duration::from_secs(hold)).await;
    pm.send(room(Op::Close)).await?;
    wait(&mut reviewer, |f| {
        matches!(f, Frame::ConfOp { op: Op::Close, .. })
    })
    .await
}
