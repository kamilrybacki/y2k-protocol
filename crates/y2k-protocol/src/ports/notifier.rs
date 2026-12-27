use y2k_protocol_core::Frame;
pub trait Notifier: Send {
    fn notify(&self, frame: Frame) -> bool;
}
