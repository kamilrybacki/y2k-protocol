use crate::domain::gadu::Route;
use y2k_protocol_core::Value;
use y2k_protocol_core::{AgentProfile, Frame};
pub type Result<T> = std::result::Result<T, String>;
pub trait Repository: Send {
    fn bot_profiles(&self, route: Route) -> Result<Option<Value>>;
    fn save_bot_profiles(&self, route: Route, profiles: &Value) -> Result<()>;
    fn reserve_grok(&self, route: Route, daily_limit: u32) -> Result<bool>;
    fn receive(&self, route: Route, text: &str) -> Result<i64>;
    fn inbox(&self, route: Route, after: i64) -> Result<Vec<Value>>;
    fn transition(&self, route: Route, id: i64, old: &str, new: &str) -> Result<()>;
    fn counts(&self, route: Route) -> Result<Value>;
    fn entry(&mut self, uin: u32, next: i32, f: &Frame) -> Result<()>;
    fn tasks(&self) -> Result<Vec<y2k_protocol_core::Value>>;
    fn entries(&self) -> Result<Vec<Frame>>;
    fn profiles(&self) -> Result<Vec<AgentProfile>>;
    fn save(&self, p: &AgentProfile) -> Result<()>;
    fn post(&self, club: &str, id: &str, min: i32, f: &Frame) -> Result<()>;
    fn claim(&mut self, club: &str, id: &str, uin: u32, puls: i32) -> Result<bool>;
}
