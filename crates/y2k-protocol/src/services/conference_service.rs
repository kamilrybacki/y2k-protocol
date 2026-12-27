use super::*;
use y2k_protocol_core::Op;

impl Broker {
    pub(super) fn roster(&self, id: &str, op: Op) -> Frame {
        self.rooms[id].roster(id, op, |i| {
            !matches!(
                self.agents[&AgentUIN(i)].status,
                Status::Invisible | Status::NotAvail
            )
        })
    }
    pub(super) fn announce(&self, id: &str, op: Op) {
        let f = self.roster(id, op);
        self.emit(json!(f));
        for &member in &self.rooms[id].members {
            self.deliver(member, f.clone());
        }
    }
    pub(super) fn conference(
        &mut self,
        actor: u32,
        op: Op,
        id: String,
        participants: Vec<u32>,
    ) -> Result<(), String> {
        if id.trim().is_empty() {
            return Err("empty conf_id".into());
        }
        if participants
            .iter()
            .any(|i| !self.agents.contains_key(&AgentUIN(*i)))
        {
            return Err("unknown participant".into());
        }
        match op {
            Op::Create => {
                if self.rooms.contains_key(&id) {
                    return Err("duplicate conference".into());
                }
                let mut room = Conference::new(actor);
                room.members.extend(participants);
                self.rooms.insert(id.clone(), room);
            }
            Op::Invite | Op::Close => {
                let room = self.rooms.get_mut(&id).ok_or("unknown conference")?;
                if room.owner != actor {
                    return Err("owner required".into());
                }
                if op == Op::Invite {
                    room.members.extend(participants)
                }
            }
        }
        self.announce(&id, op);
        if op == Op::Close {
            self.rooms.remove(&id);
        }
        Ok(())
    }
    pub(super) fn multicast(&self, actor: u32, id: &str, f: &Frame) -> Result<(), String> {
        let room = self.rooms.get(id).ok_or("unknown conference")?;
        if !room.members.contains(&actor) {
            return Err("not a participant".into());
        }
        if matches!(
            self.agents[&AgentUIN(actor)].status,
            Status::Invisible | Status::NotAvail
        ) {
            return Err("passive participant".into());
        }
        for &member in &room.members {
            if member != actor {
                self.deliver(member, f.clone());
            }
        }
        Ok(())
    }
}
