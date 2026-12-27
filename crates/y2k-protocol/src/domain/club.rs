use super::presence::available;
use y2k_protocol_core::{AgentProfile, Status};
pub fn eligible(profile: &AgentProfile, status: Status, club: &str, min: i32) -> bool {
    available(status)
        && profile.puls >= min
        && profile
            .capabilities
            .iter()
            .any(|c| c.strip_prefix("club:") == Some(club))
}
