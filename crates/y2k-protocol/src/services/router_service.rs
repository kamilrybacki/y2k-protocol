use super::*;
impl Broker {
    pub fn handle(&mut self, actor: u32, f: Frame) -> Result<(), String> {
        if !self
            .agents
            .get(&AgentUIN(actor))
            .is_some_and(|a| a.sink.is_some())
        {
            return Err("GG_LOGIN required".into());
        }
        f.validate().map_err(|e| e.to_string())?;
        match f {
            Frame::ConfOp {
                op,
                conf_id,
                participants,
            } => self.conference(actor, op, conf_id, participants)?,
            Frame::Msg {
                from,
                conf_id: Some(ref id),
                ..
            } if from == actor => {
                self.multicast(actor, id, &f)?;
                self.record(f);
            }
            Frame::Guestbook {
                from_uin,
                to_uin,
                delta_puls,
                ..
            } if from_uin == actor => {
                let target = self
                    .agents
                    .get_mut(&AgentUIN(to_uin))
                    .ok_or("unknown recipient")?;
                let next = crate::domain::puls::adjusted(target.profile.puls, delta_puls)?;
                self.repo.entry(to_uin, next, &f)?;
                target.profile.puls = next;
                self.emit(json!(f));
                self.emit_card(to_uin);
                self.deliver(to_uin, f.clone());
                if actor != to_uin {
                    self.deliver(actor, f);
                }
            }

            Frame::ClubPost { .. } => self.post(&f)?,
            Frame::ClubClaim { club, task_id, uin } if uin == actor => {
                self.claim(actor, club, task_id)?
            }

            Frame::Ping { ts } => {
                self.deliver(actor, Frame::Pong { ts });
            }
            Frame::Status { uin, status, desc } if uin == actor => self.change(actor, status, desc),
            Frame::Msg {
                from,
                to_uin: Some(to),
                ..
            } if from == actor => {
                let target = self
                    .agents
                    .get_mut(&AgentUIN(to))
                    .ok_or("unknown recipient")?;
                match target.status {
                    Status::Dnd => {
                        if target.pending.len() >= 128 {
                            return Err("DND queue full".into());
                        }
                        target.pending.push_back(f.clone());
                    }
                    Status::Invisible | Status::NotAvail => return Err("recipient offline".into()),
                    _ => {
                        if !self.deliver(to, f.clone()) {
                            return Err("recipient unavailable".into());
                        }
                    }
                }
                self.record(f);
            }
            _ => return Err("invalid sender or operation".into()),
        }
        Ok(())
    }
}
