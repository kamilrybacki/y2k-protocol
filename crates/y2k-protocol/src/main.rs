use std::{env, net::SocketAddr, time::Duration};
use y2k_protocol::{
    adapters::{
        botapi::BotApi,
        channel, gg_hook,
        grok::{Grok, DEFAULT_MODEL},
        harness_config, http_ui, mcp,
    },
    domain::gadu::Route,
    services::{gg_service::Bridge, grok_service::GrokBot},
    App,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn secret(name: &str) -> Result<String> {
    let s = env::var(name).map_err(|_| format!("missing {name}"))?;
    if !(32..=128).contains(&s.len())
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!("{name} must contain 32-128 URL-safe characters").into());
    }
    Ok(s)
}
fn bot() -> Result<BotApi> {
    let route = Route::new(&env::var("GG_BOT_UIN")?, &env::var("GG_OWNER_UIN")?)?;
    Ok(BotApi::new(
        route,
        env::var("GG_BOT_LOGIN").unwrap_or_default(),
        env::var("GG_BOT_PASSWORD").unwrap_or_default(),
    )?)
}
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let bind = env::var("GG_BIND").unwrap_or_else(|_| "127.0.0.1:7777".into());
    match env::args().nth(1).as_deref() {
        Some("channel") => {
            return channel::stdio(
                bind.parse()?,
                harness_config::token(&env::var("GG_CHANNEL_TOKEN_FILE")?)?,
            )
            .await
        }
        Some("app-server") => {
            return harness_config::app_server(
                &env::var("GG_HARNESSES_FILE")?,
                &env::args().nth(2).ok_or("use app-server NAME")?,
            )
        }
        Some("tui") => {
            let name = env::args().nth(2).ok_or("use tui NAME [--resume]")?;
            let resume = match env::args().nth(3).as_deref() {
                None => false,
                Some("--resume") => true,
                _ => return Err("use tui NAME [--resume]".into()),
            };
            return harness_config::tui(&env::var("GG_HARNESSES_FILE")?, &name, resume, &bind);
        }
        Some("mcp") => return mcp::stdio(bind.parse()?, secret("GG_MCP_TOKEN")?).await,
        Some("doctor") => {
            let api = bot()?;
            api.check().await?;
            println!(
                "BotAPI authorization confirmed for {}. No message sent.",
                api.route.bot
            );
            return Ok(());
        }
        None | Some("serve") => {}
        _ => return Err(
            "usage: y2k-protocol [serve|mcp|doctor|channel|app-server NAME|tui NAME [--resume]]"
                .into(),
        ),
    }
    let grok_enabled = match env::var("GG_GROK").as_deref() {
        Ok("1") => true,
        Ok("0") | Err(env::VarError::NotPresent) => false,
        _ => return Err("GG_GROK must be 0 or 1".into()),
    };
    let harnesses = env::var("GG_HARNESSES_FILE").ok();
    if (grok_enabled || harnesses.is_some()) && env::var_os("GG_BOT_UIN").is_none() {
        return Err("AI bots require GG_BOT_UIN and BotAPI PUSH".into());
    }
    let ms = env::var("GG_HEARTBEAT_MS")
        .unwrap_or_else(|_| "30000".into())
        .parse::<u64>()?;
    let app = App::open(
        &env::var("GG_DB").unwrap_or_else(|_| "epuls.sqlite".into()),
        Duration::from_millis(ms),
    )?;
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    if env::var_os("GG_BOT_UIN").is_none() {
        tracing::info!(
            "Local GGAP only. BotAPI disabled. http://{}",
            listener.local_addr()?
        );
        axum::serve(listener, app.router()).await?;
        return Ok(());
    }
    let key = secret("GG_MCP_TOKEN")?;
    let hook = secret("GG_HOOK_SECRET")?;
    if key == hook {
        return Err("use distinct MCP and webhook secrets".into());
    }
    let hook_bind: SocketAddr = env::var("GG_HOOK_BIND")
        .unwrap_or_else(|_| "127.0.0.1:7778".into())
        .parse()?;
    if !listener.local_addr()?.ip().is_loopback() {
        return Err("GG mode requires loopback for UI and MCP".into());
    }
    let tls = match (env::var_os("GG_TLS_CERT"), env::var_os("GG_TLS_KEY")) {
        (Some(cert), Some(key)) => Some(gg_hook::acceptor(cert.into(), key.into())?),
        (None, None) if hook_bind.ip().is_loopback() => None,
        _ => return Err(
            "Use GG_TLS_CERT and GG_TLS_KEY for direct HTTPS, or loopback behind a trusted ingress"
                .into(),
        ),
    };
    let source = env::var("GG_BOTMASTER_IP")
        .unwrap_or_else(|_| "91.185.185.128".into())
        .parse()?;
    let hooks = tokio::net::TcpListener::bind(hook_bind).await?;
    let bridge = Bridge::attach(app.clone(), bot()?).await?;
    let mut local = app.router().merge(mcp::router(bridge.clone(), key.clone()));
    let limit = env::var("GG_DAILY_LIMIT")
        .or_else(|_| env::var("GG_GROK_DAILY_LIMIT"))
        .unwrap_or_else(|_| "30".into())
        .parse::<u32>()?;
    let grok = if grok_enabled {
        if !bridge.api.configured() {
            return Err("GG_GROK requires BotAPI PUSH credentials".into());
        }

        let model = env::var("GG_GROK_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
        let api_key = env::var("XAI_API_KEY").map_err(|_| "missing XAI_API_KEY")?;
        let name = env::var("GG_BOT_NAME").unwrap_or_else(|_| "Ania".into());
        let editable = env::var_os("GG_SETTINGS_TOKEN").is_some();
        if editable {
            let token = secret("GG_SETTINGS_TOKEN")?;
            if token == key || token == hook || token == api_key {
                return Err("use a separate GG_SETTINGS_TOKEN".into());
            }
            local = local.merge(http_ui::bot_settings(bridge.clone(), token));
        }
        bridge
            .configure_bots(
                y2k_protocol_core::json!([{"name":name,"model":model}]),
                editable,
            )
            .await?;
        let client = Grok::new(api_key)?;
        tracing::info!(daily_limit = limit, "Grok commands enabled for GG owner");
        Some(GrokBot::new(client, limit))
    } else {
        None
    };
    if let Some(file) = harnesses {
        if !bridge.api.configured() {
            return Err("terminal sessions require GG PUSH".into());
        }
        let registry = harness_config::load(&file, limit)?;
        bridge.register_sessions(registry.sessions).await?;
        if !registry.channels.is_empty() {
            local = local.merge(channel::router(bridge.clone(), registry.channels));
        }
    }
    tracing::info!(
        push_configured = bridge.api.configured(),
        "GG BotAPI hook on {hook_bind}. UI and MCP on {bind}"
    );
    let webhook = gg_hook::router_with_grok(bridge, hook, source, grok);
    tokio::select! {
        result = axum::serve(listener,local) => result?,
        result = gg_hook::serve(hooks,webhook,source,tls) => result?,
    }
    Ok(())
}
