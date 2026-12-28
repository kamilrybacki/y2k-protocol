//! An explicit owner command, separate from the MCP inbox and local agents.
use super::gg_service::Bridge;
use crate::{domain::bots::Profile, ports::gg::Answerer};
use std::{sync::Arc, time::Duration};
use tokio::{sync::Semaphore, time::timeout};

pub fn command(body: &str) -> Option<(&str, &str)> {
    let text = body.trim();
    let (cmd, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let name = cmd.strip_prefix('@').or_else(|| {
        cmd.strip_prefix('/')
            .filter(|n| n.eq_ignore_ascii_case("grok") || n.eq_ignore_ascii_case("boty"))
    })?;
    Some((name, rest.trim()))
}

pub(super) fn signed(name: &str, text: &str) -> String {
    let mut reply = format!("[{name}] {text}");
    if reply.len() > 4096 {
        reply.truncate(reply.floor_char_boundary(4096 - "…".len()));
        reply.push('…');
    }
    reply
}

pub struct GrokBot {
    model: Arc<dyn Answerer>,
    slot: Arc<Semaphore>,
    limit: u32,
}
impl GrokBot {
    pub fn new(model: impl Answerer, daily_limit: u32) -> Self {
        Self {
            model: Arc::new(model),
            slot: Arc::new(Semaphore::new(1)),
            limit: daily_limit,
        }
    }

    /// The hook already validated source, route, size, duplicates and rate.
    pub async fn ask(&self, bridge: &Bridge, profile: Profile, prompt: &str) -> String {
        if prompt.is_empty() {
            return format!(
                "Napisz @{} i pytanie, np. @{} Co słychać?",
                profile.name, profile.name
            );
        }
        if !bridge.api.configured() {
            return "Bot wymaga konfiguracji PUSH.".into();
        }
        let Ok(permit) = self.slot.clone().try_acquire_owned() else {
            return "Trwa jeszcze generowanie odpowiedzi. Spróbuj za chwilę.".into();
        };
        let route = bridge.api.route();
        let limit = self.limit;
        let reserve = bridge.app.run(move |b| b.repo.reserve_grok(route, limit));
        match timeout(Duration::from_secs(2), reserve).await {
            Ok(Some(Ok(true))) => {}
            Ok(Some(Ok(false))) => return "Dzienny limit pytań wyczerpany.".into(),
            _ => return "Nie udało się sprawdzić limitu. Spróbuj później.".into(),
        }
        let (prompt, model, api) = (prompt.to_owned(), self.model.clone(), bridge.api.clone());
        // BotAPI PULL has a 10 s deadline. Send exactly one independent PUSH.
        let ack = format!("{} myśli…", profile.name);
        tokio::spawn(async move {
            let _permit = permit;
            let reply = match model.answer(&profile, &prompt).await {
                Ok(text) => text,
                Err(reason) => {
                    tracing::warn!(%reason, "Grok request failed");
                    "Brak odpowiedzi modelu. Spróbuj później.".to_owned()
                }
            };
            if api.send(&signed(&profile.name, &reply)).await.is_err() {
                tracing::warn!("Grok PUSH unconfirmed, not retrying");
            }
        });
        ack
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_commands_and_utf8_limit() {
        assert_eq!(command(" @Łucja\n cześć "), Some(("Łucja", "cześć")));
        assert_eq!(command("/grok"), Some(("grok", "")));
        assert_eq!(command("zapytaj @Ania"), None);
        assert_eq!(command("/ania"), None);
        let text = signed("Łucja", &"🦀".repeat(1024));
        assert!(text.starts_with("[Łucja] ") && text.ends_with('…') && text.len() <= 4096);
    }
}
