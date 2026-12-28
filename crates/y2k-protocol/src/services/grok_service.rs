//! An explicit owner command, separate from the MCP inbox and local agents.
use super::gg_service::Bridge;
use crate::ports::gg::Answerer;
use std::{sync::Arc, time::Duration};
use tokio::{sync::Semaphore, time::timeout};

pub fn question(body: &str) -> Option<&str> {
    let text = body.trim();
    let (cmd, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (cmd.eq_ignore_ascii_case("/grok") || cmd.eq_ignore_ascii_case("@grok")).then(|| rest.trim())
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
    pub async fn ask(&self, bridge: &Bridge, prompt: &str) -> &'static str {
        if prompt.is_empty() {
            return "Napisz /grok i pytanie, np. /grok Co robi tokio::select!?";
        }
        if !bridge.api.configured() {
            return "Grok wymaga konfiguracji PUSH.";
        }
        let Ok(permit) = self.slot.clone().try_acquire_owned() else {
            return "Grok jeszcze odpowiada. Spróbuj za chwilę.";
        };
        let route = bridge.api.route();
        let limit = self.limit;
        let reserve = bridge.app.run(move |b| b.repo.reserve_grok(route, limit));
        match timeout(Duration::from_secs(2), reserve).await {
            Ok(Some(Ok(true))) => {}
            Ok(Some(Ok(false))) => return "Dzienny limit pytań do Groka wyczerpany.",
            _ => return "Nie udało się sprawdzić limitu. Spróbuj później.",
        }
        let (prompt, model, api) = (prompt.to_owned(), self.model.clone(), bridge.api.clone());
        // BotAPI PULL has a 10 s deadline. Send exactly one independent PUSH.
        tokio::spawn(async move {
            let _permit = permit;
            let reply = match model.answer(&prompt).await {
                Ok(text) => text,
                Err(reason) => {
                    tracing::warn!(%reason, "Grok request failed");
                    "Grok nie odpowiedział. Spróbuj później.".to_owned()
                }
            };
            if api.send(&reply).await.is_err() {
                tracing::warn!("Grok PUSH unconfirmed, not retrying");
            }
        });
        "Grok myśli…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_commands() {
        assert_eq!(question(" @Grok\n  żółć "), Some("żółć"));
        assert_eq!(question("/grok"), Some(""));
        for s in ["@grokbot hej", "/grok.pl", "wyślij @grok pytanie", "grok"] {
            assert_eq!(question(s), None);
        }
    }
}
