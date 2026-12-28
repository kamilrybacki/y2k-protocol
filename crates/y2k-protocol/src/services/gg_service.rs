use super::*;
use crate::domain::bots::Profiles;
use crate::{ports::gg::Gateway, App};
use std::sync::Arc;
use tokio::sync::watch;
use y2k_protocol_core::Value;

impl Broker {
    pub(super) fn gg_summary(&self) -> Result<Value, String> {
        let Some((r, push)) = self.bridge else {
            return Ok(Value::Null);
        };
        Ok(
            json!({"type":"GG_BRIDGE","bot":r.bot,"push":push,"counts":self.repo.counts(r)?,
            "sessions":self.sessions.values().map(|s|s.public()).collect::<Vec<_>>(),
            "bots":self.bots.as_ref().map(|(profiles,_)|profiles.value()),
            "editable":matches!(self.bots,Some((_,true)))}),
        )
    }
    pub(super) fn update_gg(&self) {
        if let Ok(v) = self.gg_summary() {
            self.emit(v)
        }
    }
}

/// All GG inbox operations go through the existing broker thread. Outbound
/// network requests must never hold that thread while waiting for Botmaster.
#[derive(Clone)]
pub struct Bridge {
    pub app: App,
    pub api: Arc<dyn Gateway>,
    changed: watch::Sender<i64>,
}
impl Bridge {
    pub async fn attach(app: App, api: impl Gateway) -> Result<Self, String> {
        let settings = (api.route(), api.configured());
        app.run(move |b| {
            b.bridge = Some(settings);
            b.bots = None;
            b.update_gg()
        })
        .await
        .ok_or("broker stopped")?;
        Ok(Self {
            app,
            api: Arc::new(api),
            changed: watch::channel(0).0,
        })
    }
    pub async fn configure_bots(&self, defaults: Value, editable: bool) -> Result<(), String> {
        let r = self.api.route();
        self.app
            .run(move |b| {
                let settings = b.repo.bot_profiles(r)?.unwrap_or(defaults);
                b.bots = Some((Profiles::parse(&settings)?, editable));
                b.update_gg();
                Ok(())
            })
            .await
            .ok_or("broker stopped")?
    }
    pub async fn profiles(&self) -> Option<Profiles> {
        self.app
            .run(|b| b.bots.as_ref().map(|(p, _)| p.clone()))
            .await
            .flatten()
    }
    pub async fn edit_bots(&self, previous: Value, next: Profiles) -> Result<bool, String> {
        let r = self.api.route();
        self.app
            .run(move |b| {
                let Some((profiles, true)) = &b.bots else {
                    return Ok(false);
                };
                if profiles.value() != previous {
                    return Ok(false);
                }
                if b.sessions.keys().any(|name| next.lookup(name).is_some()) {
                    return Ok(false);
                }
                b.repo.save_bot_profiles(r, &next.value())?;
                b.bots = Some((next, true));
                b.update_gg();
                Ok(true)
            })
            .await
            .ok_or("broker stopped")?
    }
    pub async fn receive(&self, text: String) -> Result<i64, String> {
        let r = self.api.route();
        let id = self
            .app
            .run(move |b| {
                let id = b.repo.receive(r, &text)?;
                b.update_gg();
                Ok::<_, String>(id)
            })
            .await
            .ok_or("broker stopped")??;
        self.changed.send_replace(id);
        Ok(id)
    }
    pub async fn inbox(&self, after: i64, wait: u64) -> Result<Vec<Value>, String> {
        let r = self.api.route();
        let mut rx = self.changed.subscribe();
        let query = || self.app.run(move |b| b.repo.inbox(r, after));
        let rows = query().await.ok_or("broker stopped")??;
        if rows.is_empty()
            && wait > 0
            && matches!(
                tokio::time::timeout(std::time::Duration::from_secs(wait), rx.changed()).await,
                Ok(Ok(()))
            )
        {
            return query().await.ok_or("broker stopped")?;
        }
        Ok(rows)
    }
    pub async fn summary(&self) -> Result<Value, String> {
        self.app
            .run(|b| b.gg_summary())
            .await
            .ok_or("broker stopped")?
    }
    async fn transition(
        &self,
        id: i64,
        old: &'static str,
        new: &'static str,
    ) -> Result<(), String> {
        let route = self.api.route();
        self.app
            .run(move |b| {
                b.repo.transition(route, id, old, new)?;
                b.update_gg();
                Ok(())
            })
            .await
            .ok_or("broker stopped")?
    }
    pub async fn resolve(&self, id: i64, sent: bool) -> Result<(), String> {
        self.transition(id, "unknown", if sent { "sent" } else { "open" })
            .await
    }
    pub async fn reply(&self, id: i64, text: String) -> Result<(), String> {
        crate::domain::gadu::message(&text)?;
        if !self.api.configured() {
            return Err("PUSH credentials missing".into());
        }
        // Finish bookkeeping even if the MCP caller disconnects during PUSH.
        let bridge = self.clone();
        tokio::spawn(async move {
            bridge.transition(id, "open", "sending").await?;
            let result = bridge.api.send(&text).await;
            bridge
                .transition(
                    id,
                    "sending",
                    if result.is_ok() { "sent" } else { "unknown" },
                )
                .await?;
            result
        })
        .await
        .map_err(|_| "reply interrupted")?
    }
    pub async fn delegate(&self, id: i64, club: String, summary: String) -> Result<Value, String> {
        let route = self.api.route();
        self.app
            .run(move |b| {
                let pending = b.repo.inbox(route, id - 1)?;
                if !pending
                    .first()
                    .is_some_and(|row| row["id"] == id && row["state"] == "open")
                {
                    return Err("no open message with that id".into());
                }
                let task_id = format!("gg-{}-{id}", route.bot);
                b.post(&Frame::ClubPost {
                    club: club.clone(),
                    task_id: task_id.clone(),
                    min_puls: 0,
                    payload: json!({"summary":summary}),
                })?;
                Ok(json!({"club":club,"task_id":task_id}))
            })
            .await
            .ok_or("broker stopped")?
    }
}
