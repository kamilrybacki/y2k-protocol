use super::*;
use crate::domain::presence::{available, public};
impl Broker {
    pub fn login(
        &mut self,
        f: Frame,
        sink: Box<dyn Notifier>,
        initial: Status,
    ) -> Result<u32, String> {
        let Frame::Login {
            uin,
            name,
            model,
            description,
            skills,
            capabilities,
        } = f
        else {
            return Err("GG_LOGIN required".into());
        };
        let id = AgentUIN(uin);
        if self.agents.get(&id).is_some_and(|a| a.sink.is_some()) {
            return Err("UIN already online".into());
        }
        let profile = AgentProfile {
            uin,
            name,
            model,
            description,
            skills,
            capabilities,
            puls: self.agents.get(&id).map_or(0, |a| a.profile.puls),
            avatar_seed: format!("gg-{uin}"),
        };
        self.repo.save(&profile)?;
        let pending = self
            .agents
            .remove(&id)
            .map(|a| a.pending)
            .unwrap_or_default();
        self.agents.insert(
            id,
            Agent {
                profile,
                status: Status::NotAvail,
                desc: String::new(),
                sink: Some(sink),
                pending,
            },
        );
        self.emit_card(uin);
        self.change(uin, initial, String::new());
        for (&AgentUIN(other), a) in &self.agents {
            if other != uin && !matches!(a.status, Status::Invisible | Status::NotAvail) {
                self.deliver(uin, public(other, a.status, &a.desc));
            }
        }
        Ok(uin)
    }
    pub fn logout(&mut self, uin: u32) {
        if let Some(a) = self.agents.get_mut(&AgentUIN(uin)) {
            a.sink = None;
            self.change(uin, Status::NotAvail, String::new())
        }
    }
    pub(super) fn change(&mut self, uin: u32, status: Status, desc: String) {
        let a = self
            .agents
            .get_mut(&AgentUIN(uin))
            .expect("authenticated agent");
        let old = a.status;
        a.status = status;
        a.desc = desc.clone();
        let visible = public(uin, status, &desc);
        self.deliver(uin, Frame::Status { uin, status, desc });
        if !(matches!(old, Status::Invisible | Status::NotAvail)
            && matches!(status, Status::Invisible | Status::NotAvail))
        {
            self.emit(json!(visible));
            for &AgentUIN(other) in self.agents.keys() {
                if other != uin {
                    self.deliver(other, visible.clone());
                }
            }
        }
        let listed = |s| !matches!(s, Status::Invisible | Status::NotAvail);
        if listed(old) != listed(status) {
            for (id, room) in &self.rooms {
                if room.members.contains(&uin) {
                    self.announce(id, y2k_protocol_core::Op::Invite)
                }
            }
        }
        if available(status) {
            let a = self.agents.get_mut(&AgentUIN(uin)).unwrap();
            while let Some(f) = a.pending.front() {
                if !a.sink.as_ref().is_some_and(|s| s.notify(f.clone())) {
                    break;
                }
                a.pending.pop_front();
            }
        }
    }
}
