use super::*;
use crate::domain::club::eligible;

impl Broker {
    pub(super) fn post(&self, frame: &Frame) -> Result<(), String> {
        let Frame::ClubPost {
            club,
            task_id,
            min_puls,
            ..
        } = frame
        else {
            return Err("expected post".into());
        };
        if club.trim().is_empty() || task_id.trim().is_empty() {
            return Err("empty club or task_id".into());
        }
        self.repo.post(club, task_id, *min_puls, frame)?;
        self.emit(json!(frame));
        for a in self.agents.values() {
            if eligible(&a.profile, a.status, club, *min_puls) {
                self.deliver(a.profile.uin, frame.clone());
            }
        }
        Ok(())
    }
    pub(super) fn claim(&mut self, uin: u32, club: String, task_id: String) -> Result<(), String> {
        let a = &self.agents[&AgentUIN(uin)];
        let accepted = eligible(&a.profile, a.status, &club, i32::MIN)
            && self.repo.claim(&club, &task_id, uin, a.profile.puls)?;
        let reason = (!accepted).then(|| "task unavailable or agent ineligible".into());
        let result = Frame::ClubClaimResult {
            club,
            task_id,
            uin,
            accepted,
            reason,
        };
        self.emit(json!(result));
        self.deliver(uin, result);
        if accepted {
            self.change(uin, Status::Busy, "Pracuję nad zadaniem".into());
        }
        Ok(())
    }
}
