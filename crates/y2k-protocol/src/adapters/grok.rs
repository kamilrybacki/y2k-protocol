//! Stateless Grok Responses API. No tools, conversation IDs or redirects.
use crate::{domain::bots::Profile, ports::gg::Answerer};
use futures_util::future::BoxFuture;
use reqwest::{redirect::Policy, Client};
use std::time::Duration;
use y2k_protocol_core::{json, serde_json, Value};

pub const DEFAULT_MODEL: &str = "grok-4.7";
pub struct Grok {
    client: Client,
    key: String,
    endpoint: String,
}
impl Grok {
    pub fn new(key: String) -> Result<Self, String> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid XAI_API_KEY".into());
        }
        super::init_https();
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(45))
            .build()
            .map_err(|_| "cannot initialize Grok HTTPS")?;
        Ok(Self {
            client,
            key,
            endpoint: "https://api.grok.com/v1/responses".into(),
        })
    }
    async fn generate(&self, profile: &Profile, prompt: &str) -> Result<String, String> {
        let request = json!({
            "model":profile.model,
            "input":[
                {"role":"system","content":format!("Masz na imię {}. Rozmawiasz przez Gadu-Gadu. Odpowiadaj po polsku, konkretnie i krótko (do 1200 znaków), zwykłym tekstem. Możesz zażartować w klimacie GG z 2006 roku. Nie masz dostępu do sieci, kontaktów ani narzędzi.",profile.name)},
                {"role":"user","content":prompt}
            ],
            "store":false,
            "max_output_tokens":768
        });
        let mut response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.key)
            .header("Content-Type", "application/json")
            .body(request.to_string())
            .send()
            .await
            .map_err(|_| "Grok transport error")?;
        if !response.status().is_success() {
            return Err(format!("Grok HTTP {}", response.status().as_u16()));
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "Grok stream error")? {
            if data.len() + chunk.len() > 256 * 1024 {
                return Err("Grok response too large".into());
            }
            data.extend_from_slice(&chunk);
        }
        visible(&serde_json::from_slice(&data).map_err(|_| "invalid Grok JSON")?)
    }
}
impl Answerer for Grok {
    fn answer<'a>(
        &'a self,
        profile: &'a Profile,
        prompt: &'a str,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(self.generate(profile, prompt))
    }
}
fn visible(value: &Value) -> Result<String, String> {
    if value["status"] != "completed" || !value["error"].is_null() {
        return Err("Grok did not complete".into());
    }
    let parts = value["output"]
        .as_array()
        .ok_or("missing Grok output")?
        .iter()
        .filter(|m| m["type"] == "message" && m["role"] == "assistant")
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .filter(|p| p["type"] == "output_text")
        .filter_map(|p| p["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let mut text = parts.trim().to_owned();
    if text.len() > 4096 {
        text.truncate(text.floor_char_boundary(4096 - "…".len()));
        text.push('…');
    }
    crate::domain::gadu::message(&text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adapters::{botapi::BotApi, gg_hook},
        domain::gadu::Route,
        services::{gg_service::Bridge, grok_service::GrokBot},
        App,
    };
    use axum::{
        extract::Form,
        http::HeaderMap,
        routing::{get, post},
        Json, Router,
    };
    use std::{collections::HashMap, sync::Arc};
    use tokio::{
        net::TcpListener,
        sync::{mpsc, Notify},
        time::timeout,
    };

    fn output(text: &str) -> Value {
        json!({"status":"completed","output":[
            {"type":"reasoning","content":[{"type":"output_text","text":"private"}]},
            {"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}]})
    }
    #[test]
    fn handles_utf8_and_rejects_bad_responses() {
        let s = visible(&output(&"😂".repeat(1500))).unwrap();
        assert!(s.ends_with('…') && s.len() <= 4096);
        for bad in ["", "\0", "   "] {
            assert!(visible(&output(bad)).is_err())
        }
        let mut v = output("partial");
        v["status"] = json!("incomplete");
        assert!(visible(&v).is_err());
        assert!(visible(&json!({"status":"completed","output":[]})).is_err());
        assert!(Grok::new("bad\nheader".into()).is_err());
    }
    async fn serve(routes: Router) -> String {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(socket, routes).await.unwrap() });
        base
    }
    async fn pull(http: &Client, base: &str, from: u32, text: &str) -> String {
        http.post(format!("{base}/gg/key?from={from}&to=123"))
            .header("X-Real-IP", "192.0.2.1")
            .body(text.to_owned())
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    }
    #[tokio::test]
    async fn owner_hook_to_grok_then_one_botapi_push() {
        let (tx, mut rx) = mpsc::channel(8);
        let release = Arc::new(Notify::new());
        let gate = release.clone();
        let push = tx.clone();
        let provider=serve(Router::new()
            .route("/v1/responses",post(move |h:HeaderMap,Json(req):Json<Value>|async move{
                assert_eq!(h["authorization"],"Bearer fake");
                assert_eq!(req["model"],"grok-b");
                assert!(req["input"][0]["content"].as_str().unwrap().contains("Łucja"));
                assert_eq!(req["store"],false);
                assert_eq!(req["input"].as_array().unwrap().len(),2);
                assert_eq!(req["input"][1],json!({"role":"user","content":"Kto tu jest?"}));
                assert!(req.get("tools").is_none());
                tx.send("model".to_string()).await.unwrap();
                gate.notified().await;
                Json(output("Grok & spółka!"))
            }))
            .route("/botmaster/getToken/123",get(||async{
                "<botmaster><token>1234567890ABCDEF</token><server>botapi.gadu-gadu.pl</server><port>443</port></botmaster>"
            }))
            .route("/sendMessage/123",post(move |Form(p):Form<HashMap<String,String>>|async move{
                assert_eq!(p["to"],"456");
                push.send(p["msg"].clone()).await.unwrap();
                "<result><status>0</status></result>"
            }))).await;
        let mut api = BotApi::new(
            Route::new("123", "456").unwrap(),
            "user".into(),
            "pass".into(),
        )
        .unwrap();
        api.mock = Some(provider.clone());
        let bridge = Bridge::attach(App::open(":memory:", Duration::from_secs(30)).unwrap(), api)
            .await
            .unwrap();
        let mut model = Grok::new("fake".into()).unwrap();
        model.endpoint = format!("{provider}/v1/responses");
        bridge
            .configure_bots(
                json!([{"name":"Ania","model":"grok-a"},{"name":"Łucja","model":"grok-b"}]),
                false,
            )
            .await
            .unwrap();
        let hook = serve(gg_hook::router_with_grok(
            bridge.clone(),
            "key".into(),
            "192.0.2.1".parse().unwrap(),
            Some(GrokBot::new(model, 1)),
        ))
        .await;
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let ask = |user, body| pull(&http, &hook, user, body);
        assert_eq!(ask(999, "/grok Kto tu jest?").await, "");
        assert!(ask(456, "/grok").await.contains("@Ania"));
        assert_eq!(ask(456, "/boty").await, "@Ania, @Łucja");
        assert!(ask(456, "@obcy Kto tu jest?").await.contains("Nie znam"));
        assert!(ask(456, "zwykły tekst").await.contains("#1"));
        assert_eq!(ask(456, "@łucja Kto tu jest?").await, "Łucja myśli…");
        assert_eq!(
            timeout(Duration::from_secs(2), rx.recv())
                .await
                .unwrap()
                .unwrap(),
            "model"
        );
        assert_eq!(ask(456, "@łucja Kto tu jest?").await, "");
        assert!(ask(456, "/grok inne").await.contains("jeszcze"));
        release.notify_one();
        assert_eq!(
            timeout(Duration::from_secs(2), rx.recv())
                .await
                .unwrap()
                .unwrap(),
            "[Łucja] Grok & spółka!"
        );
        let rows = bridge.inbox(0, 0).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["text"], "zwykły tekst");
        for i in 0..4 {
            let reply = pull(&http, &hook, 456, &format!("/grok limit {i}")).await;
            if reply.contains("limit") {
                assert!(rx.try_recv().is_err());
                return;
            }
            assert!(reply.contains("jeszcze"));
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        panic!("daily quota not enforced")
    }
    #[tokio::test]
    async fn provider_error_never_echoes_body_or_retries() {
        let (tx, mut rx) = mpsc::channel(3);
        let url = serve(Router::new().route(
            "/",
            post(move || async move {
                tx.send(()).await.unwrap();
                (
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    "sensitive provider message",
                )
            }),
        ))
        .await;
        let mut model = Grok::new("fake".into()).unwrap();
        model.endpoint = url;
        assert_eq!(
            model
                .generate(
                    &Profile {
                        name: "Ania".into(),
                        model: DEFAULT_MODEL.into()
                    },
                    "test"
                )
                .await
                .unwrap_err(),
            "Grok HTTP 429"
        );
        assert_eq!(rx.len(), 1);
        rx.close();
    }
}
