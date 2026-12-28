//! Trusted local configuration. No command strings, remote endpoints or shell evaluation.
use super::{channel::Channel, codex::Codex};
use crate::{domain::bots::check_name, services::harnesses::Session};
use std::{
    collections::BTreeSet, env, fs, net::SocketAddr, path::Path, process::Command, sync::Arc,
};
use y2k_protocol_core::{json, serde_json, Value};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn token(path: &str) -> Result<String> {
    if !Path::new(path).is_absolute() {
        return Err("use absolute token_file path".into());
    }
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > 130 {
        return Err("invalid token file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("token_file needs mode 0600".into());
        }
    }
    let value = fs::read_to_string(path)?.trim_end().to_owned();
    if !(32..=128).contains(&value.len())
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err("invalid local token".into());
    }
    Ok(value)
}
struct Entry {
    name: String,
    model: String,
    workspace: String,
    token_file: String,
    thread: String,
    server: Option<SocketAddr>,
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing field {k}").into())
}
fn entries(path: &str) -> Result<Vec<Entry>> {
    let v: Value = serde_json::from_slice(&fs::read(path)?)?;
    let list = v
        .as_array()
        .filter(|a| (1..=12).contains(&a.len()))
        .ok_or("expected 1-12 harnesses")?;
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut configs = Vec::new();
    for row in list {
        let name = field(row, "name")?;
        check_name(name)?;
        let model = field(row, "model")?;
        if model.len() > 100
            || !model.as_bytes()[0].is_ascii_alphanumeric()
            || !model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        {
            return Err("invalid model id".into());
        }
        let workspace = Path::new(field(row, "workspace")?);
        if !workspace.is_absolute() || !workspace.is_dir() {
            return Err("workspace must be an existing absolute directory".into());
        }
        let workspace = workspace
            .canonicalize()?
            .into_os_string()
            .into_string()
            .map_err(|_| "invalid workspace")?;
        let thread = field(row, "thread")?.to_ascii_lowercase();
        if thread.len() != 36
            || !thread.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return Err("thread must be a UUID".into());
        }
        if !names.insert(name.to_lowercase()) || !ids.insert(thread.clone()) {
            return Err("duplicate name or thread".into());
        }
        let server = match field(row, "harness")? {
            "codex" => {
                let addr: SocketAddr = field(row, "server")?.parse()?;
                if !addr.ip().is_loopback() || addr.port() == 0 {
                    return Err("Codex requires a loopback socket".into());
                }
                Some(addr)
            }
            "claude" => None,
            _ => return Err("expected codex or claude".into()),
        };
        let token_file = field(row, "token_file")?.to_string();
        if row.as_object().unwrap().len() != 6 + usize::from(server.is_some()) {
            return Err("unexpected harness setting".into());
        }
        configs.push(Entry {
            name: name.into(),
            model: model.into(),
            workspace,
            token_file,
            thread,
            server,
        });
    }
    Ok(configs)
}

pub struct Registry {
    pub sessions: Vec<Session>,
    pub channels: Vec<Arc<Channel>>,
}
pub fn load(path: &str, limit: u32) -> Result<Registry> {
    let mut sessions = Vec::new();
    let mut channels = Vec::new();
    let mut secrets = BTreeSet::new();
    for e in entries(path)? {
        let key = token(&e.token_file)?;
        if [
            "GG_MCP_TOKEN",
            "GG_HOOK_SECRET",
            "GG_SETTINGS_TOKEN",
            "XAI_API_KEY",
            "GG_BOT_PASSWORD",
        ]
        .iter()
        .any(|k| env::var(k).ok().as_ref() == Some(&key))
            || !secrets.insert(key.clone())
        {
            return Err("use distinct credentials per session".into());
        }
        if let Some(addr) = e.server {
            let codex = Codex {
                addr,
                token: key,
                workspace: e.workspace,
                thread: e.thread,
                model: e.model.clone(),
            };
            sessions.push(Session::new(
                e.name,
                "Codex",
                e.model,
                Arc::new(codex),
                limit,
            ));
        } else {
            let channel = Arc::new(Channel::new(key, e.workspace));
            sessions.push(Session::new(
                e.name,
                "Claude Code",
                e.model,
                channel.clone(),
                limit,
            ));
            channels.push(channel);
        }
    }
    Ok(Registry { sessions, channels })
}

fn get(path: &str, name: &str) -> Result<Entry> {
    entries(path)?
        .into_iter()
        .find(|e| e.name.to_lowercase() == name.to_lowercase())
        .ok_or_else(|| "unknown session name".into())
}

/// Run an authenticated listener for the named workspace. Never bind a public interface.
pub fn app_server(path: &str, name: &str) -> Result<()> {
    let e = get(path, name)?;
    let server = e.server.ok_or("app-server requires a Codex entry")?;
    token(&e.token_file)?;
    let mut cmd = Command::new("codex");
    cmd.args([
        "app-server",
        "--listen",
        &format!("ws://{server}"),
        "--ws-auth",
        "capability-token",
        "--ws-token-file",
        &e.token_file,
    ]);
    launch(cmd, &e.workspace)
}

/// Launch the real interactive client with inherited terminal descriptors.
/// Called manually from a terminal, never from a webhook.
pub fn tui(path: &str, name: &str, resume: bool, bind: &str) -> Result<()> {
    let e = get(path, name)?;
    let cmd = if let Some(addr) = e.server {
        let mut c = Command::new("codex");
        c.env("Y2K_REMOTE_TOKEN", token(&e.token_file)?).args([
            "resume",
            "--model",
            &e.model,
            "--remote",
            &format!("ws://{addr}"),
            "--remote-auth-token-env",
            "Y2K_REMOTE_TOKEN",
            &e.thread,
        ]);
        c
    } else {
        let config = json!({"mcpServers":{"y2k":{"command":env::current_exe()?.to_str().ok_or("invalid path")?,
            "args":["channel"],"env":{"GG_CHANNEL_TOKEN_FILE":e.token_file,"GG_BIND":bind}}}});
        let mut c = Command::new("claude");
        c.args([
            "--model",
            &e.model,
            if resume { "--resume" } else { "--session-id" },
            &e.thread,
            "--mcp-config",
            &config.to_string(),
            "--dangerously-load-development-channels",
            "server:y2k",
        ]);
        c
    };
    launch(cmd, &e.workspace)
}
fn launch(mut cmd: Command, workspace: &str) -> Result<()> {
    for (k, _) in env::vars_os() {
        if k.to_string_lossy().starts_with("GG_") || k == "XAI_API_KEY" {
            cmd.env_remove(k);
        }
    }
    if !cmd.current_dir(workspace).status()?.success() {
        return Err("terminal closed with error".into());
    }
    Ok(())
}
