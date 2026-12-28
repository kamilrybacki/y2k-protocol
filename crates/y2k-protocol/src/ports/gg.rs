use crate::domain::gadu::Route;
use futures_util::future::BoxFuture;
use y2k_protocol_core::Status;
pub type Operation<'a> = BoxFuture<'a, Result<(), String>>;
pub trait Gateway: Send + Sync + 'static {
    fn route(&self) -> Route;
    fn configured(&self) -> bool;
    fn check(&self) -> Operation<'_>;
    fn send<'a>(&'a self, text: &'a str) -> Operation<'a>;
    fn status<'a>(&'a self, status: Status, desc: &'a str) -> Operation<'a>;
}

/// Only public profile settings and question text cross this boundary. No BotAPI, MCP or address access.
pub trait Answerer: Send + Sync + 'static {
    fn answer<'a>(
        &'a self,
        profile: &'a crate::domain::bots::Profile,
        prompt: &'a str,
    ) -> BoxFuture<'a, Result<String, String>>;
}
