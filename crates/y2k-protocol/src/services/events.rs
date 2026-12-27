use super::*;
use crate::domain::presence::public;
use y2k_protocol_core::{json, Op, Value};

impl Broker {
    fn card(&self, id: u32) -> Value {
        let a = &self.agents[&AgentUIN(id)];
        json!({"type":"PROFILE","profile":a.profile,"presence":public(id,a.status,&a.desc)})
    }
    pub(crate) fn view(&self, id: u32) -> Option<Value> {
        self.agents.get(&AgentUIN(id))?;
        let card = self.card(id);
        self.emit(json!({"type":"PROFILE_VIEW","uin":id}));
        Some(card)
    }
    pub(super) fn emit(&self, v: Value) {
        if self.events.receiver_count() != 0 {
            let _ = self.events.send(v.to_string());
        }
    }
    pub(super) fn emit_card(&self, id: u32) {
        self.emit(self.card(id))
    }
    pub(super) fn record(&mut self, frame: Frame) {
        if self.history.len() == 200 {
            self.history.pop_front();
        }
        self.emit(json!(frame));
        self.history.push_back(frame);
    }
    pub(crate) fn subscribe(
        &self,
    ) -> Result<(String, tokio::sync::broadcast::Receiver<String>), String> {
        let profiles: Vec<_> = self.agents.keys().map(|id| self.card(id.0)).collect();
        let rooms: Vec<_> = self
            .rooms
            .keys()
            .map(|id| self.roster(id, Op::Create))
            .collect();
        let snapshot = json!({"type":"SNAPSHOT","gg":self.gg_summary()?,"profiles":profiles,"rooms":rooms,"messages":self.history,
 "tasks":self.repo.tasks()?,"entries":self.repo.entries()?});
        Ok((snapshot.to_string(), self.events.subscribe()))
    }
}
