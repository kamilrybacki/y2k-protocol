//! Dedicated endpoint for a trusted loopback proxy or IP-filtered native TLS.
use crate::{
    domain::gadu::{message, Throttle},
    services::{
        gg_service::Bridge,
        grok_service::{command, GrokBot},
    },
};
use axum::{
    body::to_bytes,
    extract::{Path, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

struct Hook {
    bridge: Bridge,
    secret: String,
    source: IpAddr,
    throttle: Mutex<Throttle>,
    grok: Option<GrokBot>,
}
pub fn router(bridge: Bridge, secret: String, source: IpAddr) -> Router {
    router_with_grok(bridge, secret, source, None)
}
pub fn router_with_grok(
    bridge: Bridge,
    secret: String,
    source: IpAddr,
    grok: Option<GrokBot>,
) -> Router {
    Router::new()
        .route("/gg/{secret}", post(pull))
        .with_state(Arc::new(Hook {
            bridge,
            secret,
            source,
            grok,
            throttle: Mutex::new(Throttle::default()),
        }))
}
async fn pull(State(h): State<Arc<Hook>>, Path(secret): Path<String>, req: Request) -> Response {
    let mut ips = req.headers().get_all("x-real-ip").iter();
    let ip = ips
        .next()
        .and_then(|v| v.to_str().ok()?.parse::<IpAddr>().ok());
    let direct = req.extensions().get::<Direct>().is_some();
    if secret != h.secret || (!direct && (ip != Some(h.source) || ips.next().is_some())) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Fail closed on ambiguous routing, including duplicated query keys.
    let Ok(Query(pairs)) = Query::<Vec<(String, String)>>::try_from_uri(req.uri()) else {
        return silent();
    };
    if pairs.len() != 2 {
        return silent();
    }
    let q: HashMap<_, _> = pairs.into_iter().collect();
    let (Some(from), Some(to)) = (q.get("from"), q.get("to")) else {
        return silent();
    };
    if !h.bridge.api.route().accepts(from, to) {
        return silent();
    }
    // Only read a body after the allowlist check.
    let Ok(Ok(bytes)) =
        tokio::time::timeout(Duration::from_secs(3), to_bytes(req.into_body(), 4096)).await
    else {
        return silent();
    };
    let Ok(body) = std::str::from_utf8(&bytes) else {
        return silent();
    };
    if message(body).is_err() || !h.throttle.lock().await.admit(Instant::now(), body) {
        return silent();
    }
    if body.trim() == "/ping" {
        return "y2k-protocol • PONG".into_response();
    }
    if let Some((name, prompt)) = command(body) {
        let listing = body.trim().eq_ignore_ascii_case("/boty");
        if let Some(text) = h.bridge.route_session(name, prompt, listing).await {
            return text.into_response();
        }
        if let Some(bot) = &h.grok {
            let Ok(Some(profiles)) =
                tokio::time::timeout(Duration::from_secs(1), h.bridge.profiles()).await
            else {
                return "Ustawienia botów są niedostępne.".into_response();
            };
            if listing {
                return profiles.list().into_response();
            }
            if let Some(profile) = profiles.lookup(name) {
                return bot
                    .ask(&h.bridge, profile.clone(), prompt)
                    .await
                    .into_response();
            }
            if body.trim_start().starts_with('@') {
                return format!(
                    "Nie znam tego imienia. Dostępne boty to {}.",
                    profiles.list()
                )
                .into_response();
            }
        } else if listing || name.eq_ignore_ascii_case("grok") || body.trim_start().starts_with('@')
        {
            return "Boty AI są wyłączone.".into_response();
        }
    }
    match tokio::time::timeout(Duration::from_secs(4), h.bridge.receive(body.to_owned())).await {
        Ok(Ok(id)) => format!("Zapisano wiadomość #{id}.").into_response(),
        _ => "Nie udało się potwierdzić zapisu. Sprawdź skrzynkę bota.".into_response(),
    }
}
fn silent() -> Response {
    (StatusCode::OK, "").into_response()
}

use std::{io, net::SocketAddr, path::PathBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{
    rustls::{
        pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
        ServerConfig,
    },
    server::TlsStream,
    TlsAcceptor,
};

#[derive(Clone)]
struct Direct;
struct FilteredTls {
    tcp: TcpListener,
    tls: TlsAcceptor,
    source: IpAddr,
}
pub fn acceptor(chain: PathBuf, key: PathBuf) -> Result<TlsAcceptor, Box<dyn std::error::Error>> {
    let certs = CertificateDer::pem_file_iter(chain)?.collect::<Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_file(key)?;
    let config = ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(certs, key)?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}
impl axum::serve::Listener for FilteredTls {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (socket, addr) = axum::serve::Listener::accept(&mut self.tcp).await;
            if addr.ip() != self.source {
                continue;
            }
            if let Ok(Ok(stream)) =
                tokio::time::timeout(Duration::from_secs(3), self.tls.accept(socket)).await
            {
                return (stream, addr);
            }
        }
    }
}
pub async fn serve(
    tcp: TcpListener,
    router: Router,
    source: IpAddr,
    tls: Option<TlsAcceptor>,
) -> io::Result<()> {
    match tls {
        Some(tls) => {
            axum::serve(
                FilteredTls { tcp, tls, source },
                router.layer(axum::Extension(Direct)),
            )
            .await
        }
        None if tcp.local_addr()?.ip().is_loopback() => axum::serve(tcp, router).await,
        None => Err(io::Error::other("plaintext webhook requires loopback")),
    }
}
