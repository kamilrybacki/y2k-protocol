//! GG network numbers form a different namespace from local GGAP agents.
use y2k_protocol_core::Status;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub bot: u32,
    pub owner: u32,
}

pub fn number(input: &str) -> Result<u32, String> {
    if input.is_empty()
        || input.len() > 9
        || !input.bytes().all(|c| c.is_ascii_digit())
        || input.starts_with('0')
    {
        return Err("expected a positive GG number of at most 9 digits".into());
    }
    input.parse().map_err(|_| "invalid GG number".into())
}
impl Route {
    pub fn new(bot: &str, owner: &str) -> Result<Self, String> {
        let route = Self {
            bot: number(bot)?,
            owner: number(owner)?,
        };
        if route.bot == route.owner {
            return Err("use separate bot and owner numbers".into());
        }
        Ok(route)
    }
    pub fn accepts(self, from: &str, to: &str) -> bool {
        number(from) == Ok(self.owner) && number(to) == Ok(self.bot)
    }
}
pub fn message(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.contains('\0') || text.len() > 4096 {
        return Err("expected non-empty text of up to 4096 UTF-8 bytes without NUL".into());
    }
    Ok(())
}
pub fn status_code(status: Status, desc: &str) -> Result<u8, String> {
    if desc.len() > 255 || desc.contains('\0') {
        return Err("GG description exceeds 255 bytes or contains NUL".into());
    }
    let pair = match status {
        Status::Avail => (2, 4),
        Status::Busy => (3, 5),
        Status::Invisible => (20, 22),
        Status::Ffc => (23, 24),
        Status::Dnd => (33, 34),
        Status::NotAvail => return Err("BotAPI cannot set NOT_AVAIL".into()),
    };
    Ok(if desc.is_empty() { pair.0 } else { pair.1 })
}

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Only authenticated owner messages can allocate a slot. No per-stranger state.
#[derive(Default)]
pub struct Throttle(VecDeque<(Instant, String)>);
impl Throttle {
    pub fn admit(&mut self, now: Instant, body: &str) -> bool {
        while self
            .0
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) >= Duration::from_secs(60))
        {
            self.0.pop_front();
        }
        let text = body.trim();
        if self.0.len() >= 10
            || self
                .0
                .iter()
                .any(|(t, s)| now.duration_since(*t) < Duration::from_secs(10) && s == text)
        {
            return false;
        }
        self.0.push_back((now, text.to_owned()));
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn throttle_is_bounded_and_expires() {
        let mut t = Throttle::default();
        let start = Instant::now();
        assert!(t.admit(start, "one"));
        assert!(!t.admit(start, " one "));
        let later = start + Duration::from_secs(10);
        assert!(t.admit(later, "one"));
        for i in 0..8 {
            assert!(t.admit(later, &i.to_string()))
        }
        assert!(!t.admit(later, "blocked"));
        assert!(t.admit(start + Duration::from_secs(60), "allowed"));
    }
    #[test]
    fn status_pairs() {
        for (s, n, m) in [
            (Status::Avail, 2, 4),
            (Status::Busy, 3, 5),
            (Status::Invisible, 20, 22),
            (Status::Ffc, 23, 24),
            (Status::Dnd, 33, 34),
        ] {
            assert_eq!(status_code(s, ""), Ok(n));
            assert_eq!(status_code(s, "ą"), Ok(m))
        }
        assert!(status_code(Status::NotAvail, "").is_err());
        assert!(status_code(Status::Avail, &"ą".repeat(128)).is_err())
    }
}
