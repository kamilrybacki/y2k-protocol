use std::collections::BTreeSet;
use y2k_protocol_core::{Frame, Op};
pub struct Conference {
    pub owner: u32,
    pub members: BTreeSet<u32>,
}
impl Conference {
    pub fn new(owner: u32) -> Self {
        Self {
            owner,
            members: BTreeSet::from([owner]),
        }
    }
    pub fn roster(&self, id: &str, op: Op, visible: impl Fn(u32) -> bool) -> Frame {
        Frame::ConfOp {
            conf_id: id.into(),
            op,
            participants: self
                .members
                .iter()
                .copied()
                .filter(|i| visible(*i))
                .collect(),
        }
    }
}
