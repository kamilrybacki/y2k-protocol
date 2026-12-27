use y2k_protocol_core::{Frame, Status};
pub fn available(status: Status) -> bool {
    matches!(status, Status::Avail | Status::Ffc)
}
pub fn public(uin: u32, status: Status, desc: &str) -> Frame {
    let (status, desc) = match status {
        Status::Invisible | Status::NotAvail => (Status::NotAvail, ""),
        _ => (status, desc),
    };
    Frame::Status {
        uin,
        status,
        desc: desc.into(),
    }
}
