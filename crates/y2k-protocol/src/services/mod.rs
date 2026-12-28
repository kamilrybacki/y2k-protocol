pub mod club_service;
pub mod conference_service;
mod events;
pub mod harnesses;
pub mod presence_service;
pub mod router_service;

use crate::domain::conference::Conference;
use crate::ports::{notifier::Notifier, repository::Repository};
use std::collections::{BTreeMap, VecDeque};
use y2k_protocol_core::{json, AgentProfile, AgentUIN, Frame, Status};

pub struct Agent {
    pub profile: AgentProfile,
    pub status: Status,
    desc: String,
    sink: Option<Box<dyn Notifier>>,
    pending: VecDeque<Frame>,
}

pub struct Broker {
    sessions: BTreeMap<String, harnesses::Session>,
    bots: Option<(crate::domain::bots::Profiles, bool)>,
    bridge: Option<(crate::domain::gadu::Route, bool)>,
    events: tokio::sync::broadcast::Sender<String>,
    history: VecDeque<Frame>,
    rooms: BTreeMap<String, Conference>,
    repo: Box<dyn Repository>,
    agents: BTreeMap<AgentUIN, Agent>,
}
impl Broker {
    pub fn new(repo: Box<dyn Repository>) -> Result<Self, String> {
        let mut agents = BTreeMap::new();
        for profile in repo.profiles()? {
            agents.insert(
                AgentUIN(profile.uin),
                Agent {
                    profile,
                    status: Status::NotAvail,
                    desc: String::new(),
                    sink: None,
                    pending: VecDeque::new(),
                },
            );
        }
        Ok(Self {
            bridge: None,
            sessions: BTreeMap::new(),
            bots: None,
            events: tokio::sync::broadcast::channel(256).0,
            history: VecDeque::new(),
            agents,
            repo,
            rooms: BTreeMap::new(),
        })
    }
    fn deliver(&self, id: u32, f: Frame) -> bool {
        self.agents
            .get(&AgentUIN(id))
            .and_then(|a| a.sink.as_ref())
            .is_some_and(|s| s.notify(f))
    }
}
pub mod gg_service;
pub mod grok_service;
