//! GGAP. One JSON object per text frame. Encoders append LF.
use serde::{Deserialize, Serialize};
pub use serde_json::{self, json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentUIN(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Ffc,
    Avail,
    Busy,
    Dnd,
    Invisible,
    NotAvail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfile {
    pub uin: u32,
    pub name: String,
    pub description: String,
    pub model: String,
    pub skills: Vec<String>,
    pub capabilities: Vec<String>,
    pub puls: i32,
    pub avatar_seed: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Op {
    Create,
    Invite,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Frame {
    #[serde(rename = "GG_LOGIN")]
    Login {
        uin: u32,
        name: String,
        description: String,
        model: String,
        skills: Vec<String>,
        capabilities: Vec<String>,
    },
    #[serde(rename = "GG_STATUS")]
    Status {
        uin: u32,
        status: Status,
        #[serde(deserialize_with = "description")]
        desc: String,
    },
    #[serde(rename = "GG_MSG")]
    Msg {
        from: u32,
        to_uin: Option<u32>,
        conf_id: Option<String>,
        text: String,
        artifacts: Vec<String>,
        ts: i64,
    },
    #[serde(rename = "GG_CONF_OP")]
    ConfOp {
        op: Op,
        conf_id: String,
        participants: Vec<u32>,
    },
    #[serde(rename = "EPULS_CLUB_POST")]
    ClubPost {
        club: String,
        task_id: String,
        min_puls: i32,
        payload: Value,
    },
    #[serde(rename = "EPULS_CLUB_CLAIM")]
    ClubClaim {
        club: String,
        task_id: String,
        uin: u32,
    },
    #[serde(rename = "EPULS_CLUB_CLAIM_RESULT")]
    ClubClaimResult {
        club: String,
        task_id: String,
        uin: u32,
        accepted: bool,
        reason: Option<String>,
    },
    #[serde(rename = "EPULS_GUESTBOOK")]
    Guestbook {
        from_uin: u32,
        to_uin: u32,
        delta_puls: i32,
        comment: String,
    },
    #[serde(rename = "GG_PING")]
    Ping { ts: i64 },
    #[serde(rename = "GG_PONG")]
    Pong { ts: i64 },
    #[serde(rename = "GG_ERROR")]
    Error { reason: String },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid GGAP JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("expected one NDJSON record")]
    Record,
    #[error("desc exceeds 255 characters")]
    Description,
    #[error("choose exactly one of to_uin and conf_id")]
    Address,
}

fn check_desc(s: &str) -> Result<(), Error> {
    if s.chars().count() > 255 {
        Err(Error::Description)
    } else {
        Ok(())
    }
}
fn description<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    check_desc(&s).map_err(serde::de::Error::custom)?;
    Ok(s)
}
impl Frame {
    pub fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Status { desc, .. } => check_desc(desc),
            Self::Msg {
                to_uin, conf_id, ..
            } if to_uin.is_some() == conf_id.is_some() => Err(Error::Address),
            _ => Ok(()),
        }
    }
    pub fn encode(&self) -> Result<String, Error> {
        self.validate()?;
        let mut s = serde_json::to_string(self)?;
        s.push('\n');
        Ok(s)
    }
    pub fn decode(s: &str) -> Result<Self, Error> {
        let line = s
            .strip_suffix("\r\n")
            .or_else(|| s.strip_suffix('\n'))
            .unwrap_or(s);
        if line.is_empty() || line.contains(['\r', '\n']) {
            return Err(Error::Record);
        }
        let f: Self = serde_json::from_str(line)?;
        f.validate()?;
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_wire_shapes() {
        let rows = [
            json!({"type":"GG_LOGIN","uin":1,"name":"Dev","description":"hi","model":"tiny","skills":["rust"],"capabilities":[]}),
            json!({"type":"GG_STATUS","uin":1,"status":"NOT_AVAIL","desc":"ą\n😸"}),
            json!({"type":"GG_MSG","from":1,"to_uin":2,"conf_id":null,"text":"x","artifacts":["a"],"ts":-1}),
            json!({"type":"GG_CONF_OP","op":"INVITE","conf_id":"r","participants":[1,2]}),
            json!({"type":"EPULS_CLUB_POST","club":"a","task_id":"b","min_puls":-1,"payload":{"a":[true,null]}}),
            json!({"type":"EPULS_CLUB_CLAIM","club":"a","task_id":"b","uin":2}),
            json!({"type":"EPULS_CLUB_CLAIM_RESULT","club":"a","task_id":"b","uin":2,"accepted":true,"reason":null}),
            json!({"type":"EPULS_GUESTBOOK","from_uin":1,"to_uin":2,"delta_puls":2,"comment":"♡"}),
            json!({"type":"GG_PING","ts":3}),
            json!({"type":"GG_PONG","ts":3}),
            json!({"type":"GG_ERROR","reason":"oops"}),
        ];
        for row in rows {
            let f = Frame::decode(&row.to_string()).unwrap();
            let line = f.encode().unwrap();
            assert!(line.ends_with('\n'));
            assert_eq!(line.lines().count(), 1);
            assert_eq!(Frame::decode(&line).unwrap(), f);
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), row);
        }
    }
    #[test]
    fn unicode_limit_both_ways() {
        for n in [255, 256] {
            let f = Frame::Status {
                uin: 1,
                status: Status::Ffc,
                desc: "🦀".repeat(n),
            };
            assert_eq!(f.encode().is_ok(), n == 255);
            assert_eq!(Frame::decode(&json!(f).to_string()).is_ok(), n == 255);
        }
    }
    #[test]
    fn rejects_multiline_and_ambiguous_routes() {
        let line = Frame::Ping { ts: 0 }.encode().unwrap();
        assert!(Frame::decode(&line.replace('\n', "\r\n")).is_ok());
        assert!(Frame::decode(&line.repeat(2)).is_err());
        for (to_uin, conf_id) in [(None, None), (Some(1), Some("x".into()))] {
            assert!(Frame::Msg {
                from: 2,
                to_uin,
                conf_id,
                text: String::new(),
                artifacts: vec![],
                ts: 1
            }
            .encode()
            .is_err());
        }
    }
}
