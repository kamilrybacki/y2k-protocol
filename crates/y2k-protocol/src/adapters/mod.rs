pub mod botapi;
pub mod channel;
pub mod codex;
pub mod gg_hook;
pub mod grok;
pub mod harness_config;
pub mod http_ui;
pub mod mcp;
pub mod sqlite_repo;
pub mod ws_server;

pub fn init_https() {
    use tokio_rustls::rustls::crypto;
    if crypto::CryptoProvider::get_default().is_none() {
        let _ = crypto::aws_lc_rs::default_provider().install_default();
    }
}
