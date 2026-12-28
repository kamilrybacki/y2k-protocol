//! Locally pinned TUI sessions. GG can choose a name, never a command or path.
use super::{gg_service::Bridge, grok_service::signed};
use crate::{domain::bots::check_name, ports::gg::Harness};
use std::{sync::Arc, time::Duration};
use tokio::{sync::Semaphore, time::timeout};
use y2k_protocol_core::{json, Value};

#[derive(Clone)]
pub struct Session {
    name: String,
    kind: &'static str,
    model: String,
    provider: Arc<dyn Harness>,
    slot: Arc<Semaphore>,
    limit: u32,
}
impl Session {
    pub fn new(
        name: String,
        kind: &'static str,
        model: String,
        provider: Arc<dyn Harness>,
        limit: u32,
    ) -> Self {
        Self {
            name,
            kind,
            model,
            provider,
            slot: Arc::new(Semaphore::new(1)),
            limit,
        }
    }
    pub(super) fn public(&self) -> Value {
        let status = if self.slot.available_permits() == 0 {
            "BUSY"
        } else {
            self.provider.availability()
        };
        json!({"name":self.name,"harness":self.kind,"model":self.model,"status":status})
    }
    async fn dispatch(self, bridge: &Bridge, prompt: &str) -> String {
        if prompt.is_empty() {
            return format!("Napisz @{} i treść zadania.", self.name);
        }
        if !bridge.api.configured() || self.provider.availability() == "NOT_AVAIL" {
            return format!("{} jest offline. Sprawdź terminal.", self.name);
        }
        let Ok(permit) = self.slot.clone().try_acquire_owned() else {
            return format!("{} nadal pracuje.", self.name);
        };
        let route = bridge.api.route();
        let limit = self.limit;
        match timeout(
            Duration::from_secs(2),
            bridge.app.run(move |b| {
                let ok = b.repo.reserve_grok(route, limit)?;
                if ok {
                    b.update_gg();
                }
                Ok::<_, String>(ok)
            }),
        )
        .await
        {
            Ok(Some(Ok(true))) => {}
            Ok(Some(Ok(false))) => return "Dzienny limit pytań wyczerpany.".into(),
            _ => return "Nie udało się potwierdzić limitu.".into(),
        }
        let ack = format!("{} • przekazuję do {}.", self.name, self.kind);
        let prompt = prompt.to_string();
        let bridge = bridge.clone();
        tokio::spawn(async move {
            let reply = match timeout(Duration::from_secs(900), self.provider.run(&prompt)).await {
                Ok(Ok(answer)) => answer,
                Ok(Err(reason)) => reason.to_owned(),
                Err(_) => "Minęło 15 minut. Sprawdź sesję w terminalu przed ponowieniem.".into(),
            };
            if bridge.api.send(&signed(&self.name, &reply)).await.is_err() {
                tracing::warn!("GG delivery unconfirmed, not retrying");
            }
            drop(permit);
            bridge.refresh_sessions().await;
        });
        ack
    }
}
impl Bridge {
    pub async fn register_sessions(&self, sessions: Vec<Session>) -> Result<(), String> {
        self.app
            .run(move |b| {
                let mut active = std::collections::BTreeMap::new();
                for s in sessions {
                    check_name(&s.name)?;
                    let k = s.name.to_lowercase();
                    if b.bots.as_ref().is_some_and(|(p, _)| p.lookup(&k).is_some())
                        || active.insert(k, s).is_some()
                    {
                        return Err("duplicate GG bot name across sessions".into());
                    }
                }
                b.sessions = active;
                b.update_gg();
                Ok(())
            })
            .await
            .ok_or("broker stopped")?
    }
    pub async fn refresh_sessions(&self) {
        self.app.run(|b| b.update_gg()).await;
    }
    pub async fn route_session(&self, name: &str, prompt: &str, listing: bool) -> Option<String> {
        let key = name.to_lowercase();
        let query = self.app.run(move |b| {
            let mut all = b
                .sessions
                .values()
                .map(|s| format!("@{}", s.name))
                .collect::<Vec<_>>();
            if let Some((bots, _)) = &b.bots {
                all.push(bots.list())
            }
            let known = b
                .bots
                .as_ref()
                .is_some_and(|(bots, _)| bots.lookup(&key).is_some());
            (b.sessions.get(&key).cloned(), all.join(", "), known)
        });
        let Ok(Some((target, names, known))) = timeout(Duration::from_secs(1), query).await else {
            return Some("Broker zajęty.".into());
        };
        if listing && !names.is_empty() {
            return Some(names);
        }
        if let Some(session) = target {
            return Some(session.dispatch(self, prompt).await);
        }
        if !names.is_empty() && !known {
            return Some(format!("Nie znam tego imienia. Dostępne boty to {names}."));
        }
        None
    }
}
