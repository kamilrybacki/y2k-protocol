//! GG BotAPI 2, plain UTF-8 messages. See https://boty.gg.pl/dokumentacja/
use crate::domain::gadu::{message, status_code, Route};
use reqwest::{redirect::Policy, Client, Response};
use std::time::Duration;
use y2k_protocol_core::Status;

pub struct BotApi {
    pub route: Route,
    client: Client,
    login: String,
    password: String,
    #[cfg(test)]
    pub(crate) mock: Option<String>,
}
struct Grant {
    token: String,
    base: String,
}
fn field<'a>(root: roxmltree::Node<'a, '_>, name: &str) -> Result<&'a str, String> {
    root.children()
        .find(|c| c.has_tag_name(name))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing BotAPI {name}"))
}
fn grant(xml: &str) -> Result<Grant, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|_| "invalid BotAPI authorization XML")?;
    let root = doc.root_element();
    if !root.has_tag_name("botmaster") {
        return Err("invalid authorization response".into());
    }
    let token = field(root, "token")?;
    let host = field(root, "server")?;
    let port = field(root, "port")?;
    let label = host
        .strip_suffix(".gadu-gadu.pl")
        .ok_or("untrusted Botmaster domain")?;
    if !(label == "botapi"
        || label.strip_prefix("botapi-").is_some_and(|s| {
            s.split('-')
                .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        }))
        || !matches!(port, "80" | "443")
        || token.len() != 16
        || !token.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err("unexpected Botmaster address, port or token".into());
    }
    // BotAPI examples return port 80 even for HTTPS. Never downgrade to HTTP.
    Ok(Grant {
        token: token.to_string(),
        base: format!("https://{host}"),
    })
}
async fn xml(mut resp: Response) -> Result<String, String> {
    if resp.status() != reqwest::StatusCode::OK {
        return Err(format!("BotAPI HTTP {}", resp.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(bytes) = resp
        .chunk()
        .await
        .map_err(|_| "BotAPI response interrupted")?
    {
        if body.len() + bytes.len() > 16384 {
            return Err("oversized BotAPI response".into());
        }
        body.extend_from_slice(&bytes);
    }
    String::from_utf8(body).map_err(|_| "BotAPI response is not UTF-8".into())
}
impl BotApi {
    pub fn new(route: Route, login: String, password: String) -> Result<Self, String> {
        if login.contains(':') || login.is_empty() != password.is_empty() {
            return Err("set both BotAPI login and password or neither".into());
        }
        crate::adapters::init_https();
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "cannot initialize HTTPS")?;
        Ok(Self {
            route,
            login,
            password,
            client,
            #[cfg(test)]
            mock: None,
        })
    }
    pub fn configured(&self) -> bool {
        !self.login.is_empty()
    }
    fn endpoint<'a>(&'a self, base: &'a str) -> &'a str {
        #[cfg(test)]
        if let Some(url) = &self.mock {
            return url;
        }
        base
    }
    async fn authorize(&self) -> Result<Grant, String> {
        if !self.configured() {
            return Err("PULL only. Configure BotAPI credentials for PUSH".into());
        }
        let base = self.endpoint("https://botapi.gadu-gadu.pl");
        let resp = self
            .client
            .get(format!("{base}/botmaster/getToken/{}", self.route.bot))
            .basic_auth(&self.login, Some(&self.password))
            .send()
            .await
            .map_err(|_| "BotAPI authorization transport error")?;
        grant(&xml(resp).await?)
    }
    pub async fn check(&self) -> Result<(), String> {
        self.authorize().await.map(|_| ())
    }
    async fn post(&self, name: &str, form: &[(&str, &str)]) -> Result<(), String> {
        let grant = self.authorize().await?;
        let url = format!("{}/{name}/{}", self.endpoint(&grant.base), self.route.bot);
        let response = self
            .client
            .post(url)
            .header("Token", grant.token)
            .form(form)
            .send()
            .await
            .map_err(|_| "BotAPI transport error. Delivery uncertain, do not auto-retry")?;
        let body = xml(response).await?;
        let doc = roxmltree::Document::parse(&body).map_err(|_| "invalid BotAPI PUSH response")?;
        let root = doc.root_element();
        if !root.has_tag_name("result") || field(root, "status")? != "0" {
            return Err("BotAPI did not confirm operation".into());
        }
        Ok(())
    }
    pub async fn send(&self, text: &str) -> Result<(), String> {
        message(text)?;
        self.post(
            "sendMessage",
            &[("to", &self.route.owner.to_string()), ("msg", text)],
        )
        .await
    }
    pub async fn status(&self, s: Status, desc: &str) -> Result<(), String> {
        let code = status_code(s, desc)?;
        self.post(
            "setStatus",
            &[("status", &code.to_string()), ("desc", desc)],
        )
        .await
    }
}

use crate::ports::gg::{Gateway, Operation};
impl Gateway for BotApi {
    fn route(&self) -> Route {
        self.route
    }
    fn configured(&self) -> bool {
        BotApi::configured(self)
    }
    fn check(&self) -> Operation<'_> {
        Box::pin(BotApi::check(self))
    }
    fn send<'a>(&'a self, text: &'a str) -> Operation<'a> {
        Box::pin(BotApi::send(self, text))
    }
    fn status<'a>(&'a self, status: Status, desc: &'a str) -> Operation<'a> {
        Box::pin(BotApi::status(self, status, desc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{services::gg_service::Bridge, App};
    use axum::{
        extract::{Form, Path, State},
        http::HeaderMap,
        routing::{get, post},
        Router,
    };
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };
    type Log = Arc<Mutex<Vec<String>>>;
    const GOOD:&str="<botmaster><token>1234567890ABCDEF</token><server>botapi-2-1.gadu-gadu.pl</server><port>80</port></botmaster>";
    #[test]
    fn rejects_foreign_hosts_bad_tokens_and_nonstandard_ports() {
        assert_eq!(grant(GOOD).unwrap().base, "https://botapi-2-1.gadu-gadu.pl");
        for bad in [
            GOOD.replace("botapi-2-1", "bad"),
            GOOD.replace(".pl", ".pl.example.org"),
            GOOD.replace("80", "123"),
            GOOD.replace("ABCDEF", "A"),
        ] {
            assert!(grant(&bad).is_err())
        }
    }
    async fn auth(State(log): State<Log>, headers: HeaderMap) -> &'static str {
        assert_eq!(headers["authorization"], "Basic dXNlcjpwYXNz");
        log.lock().unwrap().push("auth".into());
        GOOD
    }
    async fn push(
        State(log): State<Log>,
        Path(op): Path<String>,
        h: HeaderMap,
        Form(p): Form<HashMap<String, String>>,
    ) -> &'static str {
        assert_eq!(h["token"], "1234567890ABCDEF");
        assert!(!h.contains_key("authorization"));
        log.lock().unwrap().push(op.clone());
        match op.as_str() {
            "sendMessage" => {
                assert_eq!(p["to"], "456");
                if p["msg"] == "error" {
                    return "<result><status>4</status></result>";
                }
                assert_eq!(p["msg"], "Cześć & +% 🦀")
            }
            "setStatus" => {
                assert_eq!(p["status"], "34");
                assert_eq!(p["desc"], "Zajęty")
            }
            _ => panic!("unexpected method"),
        }
        "<result><status>0</status></result>"
    }
    #[tokio::test]
    async fn auth_then_push_and_presence_with_exclusive_reply() {
        let log = Log::default();
        let routes = Router::new()
            .route("/botmaster/getToken/123", get(auth))
            .route("/{op}/123", post(push))
            .with_state(log.clone());
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = BotApi::new(
            Route::new("123", "456").unwrap(),
            "user".into(),
            "pass".into(),
        )
        .unwrap();
        api.mock = Some(format!("http://{}", socket.local_addr().unwrap()));
        tokio::spawn(async move { axum::serve(socket, routes).await.unwrap() });
        let bridge = Bridge::attach(App::open(":memory:", Duration::from_secs(30)).unwrap(), api)
            .await
            .unwrap();
        let id = bridge.receive("start".into()).await.unwrap();
        let (one, two) = tokio::join!(
            bridge.reply(id, "Cześć & +% 🦀".into()),
            bridge.reply(id, "Cześć & +% 🦀".into())
        );
        assert_ne!(one.is_ok(), two.is_ok(), "{one:?} {two:?}");
        assert!(bridge.inbox(0, 0).await.unwrap().is_empty());
        bridge.api.status(Status::Dnd, "Zajęty").await.unwrap();
        let id = bridge.receive("fail".into()).await.unwrap();
        assert!(bridge.reply(id, "error".into()).await.is_err());
        assert_eq!(bridge.inbox(0, 0).await.unwrap()[0]["state"], "unknown");
        assert!(bridge.reply(id, "error".into()).await.is_err());
        bridge.resolve(id, false).await.unwrap();
        assert_eq!(bridge.inbox(0, 0).await.unwrap()[0]["state"], "open");
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                "auth",
                "sendMessage",
                "auth",
                "setStatus",
                "auth",
                "sendMessage"
            ]
        );
    }
}
