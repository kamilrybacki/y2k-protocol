use crate::domain::gadu::Route;
use crate::ports::repository::{Repository, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use y2k_protocol_core::{json, Value};
use y2k_protocol_core::{serde_json, AgentProfile, Frame};

pub struct Sqlite(Connection);
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Sqlite {
    pub fn open(path: &str) -> Result<Self> {
        let mut db = Connection::open(path).map_err(err)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;",
        )
        .map_err(err)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let version: i32 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(err)?;
        if version > 3 {
            return Err("unsupported database version".into());
        }
        if version == 0 {
            tx.execute_batch("CREATE TABLE profiles(uin INTEGER PRIMARY KEY, card TEXT NOT NULL, puls INTEGER NOT NULL);
 CREATE TABLE tasks(club TEXT NOT NULL, id TEXT NOT NULL, min_puls INTEGER NOT NULL, post TEXT NOT NULL,
 owner INTEGER REFERENCES profiles(uin), PRIMARY KEY(club,id));
 PRAGMA user_version=1;").map_err(err)?;
        }
        if version < 2 {
            tx.execute_batch("CREATE TABLE guestbook(seq INTEGER PRIMARY KEY, target INTEGER NOT NULL REFERENCES profiles(uin), entry TEXT NOT NULL);
 CREATE INDEX guest_target ON guestbook(target,seq);
 PRAGMA user_version=2;").map_err(err)?;
        }
        if version < 3 {
            tx.execute_batch("CREATE TABLE gg_inbox(
              id INTEGER PRIMARY KEY AUTOINCREMENT, bot INTEGER NOT NULL, owner INTEGER NOT NULL,
              received INTEGER NOT NULL DEFAULT (unixepoch()), body TEXT NOT NULL,
              state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open','sending','sent','unknown')));
              CREATE INDEX gg_route ON gg_inbox(bot,owner,state,id);
              PRAGMA user_version=3;").map_err(err)?;
        }
        // Additive extension, independent of inbox schema. Never store prompts.
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS gg_grok_quota(
            bot INTEGER NOT NULL, owner INTEGER NOT NULL, day TEXT NOT NULL,
            used INTEGER NOT NULL, PRIMARY KEY(bot,owner));
            CREATE TABLE IF NOT EXISTS gg_bot_profiles(
            bot INTEGER NOT NULL, owner INTEGER NOT NULL, profiles TEXT NOT NULL,
            PRIMARY KEY(bot,owner));",
        )
        .map_err(err)?;
        tx.execute(
            "UPDATE gg_inbox SET state='unknown' WHERE state='sending'",
            [],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(Self(db))
    }
}
impl Repository for Sqlite {
    fn bot_profiles(&self, r: Route) -> Result<Option<Value>> {
        let raw: Option<String> = self
            .0
            .query_row(
                "SELECT profiles FROM gg_bot_profiles WHERE bot=?1 AND owner=?2",
                params![r.bot, r.owner],
                |row| row.get(0),
            )
            .optional()
            .map_err(err)?;
        raw.map(|s| serde_json::from_str(&s).map_err(err))
            .transpose()
    }
    fn save_bot_profiles(&self, r: Route, profiles: &Value) -> Result<()> {
        self.0
            .execute(
                "INSERT INTO gg_bot_profiles(bot,owner,profiles) VALUES(?1,?2,?3)
            ON CONFLICT(bot,owner) DO UPDATE SET profiles=excluded.profiles",
                params![r.bot, r.owner, profiles.to_string()],
            )
            .map_err(err)?;
        Ok(())
    }
    fn reserve_grok(&self, r: Route, daily_limit: u32) -> Result<bool> {
        if daily_limit == 0 {
            return Ok(false);
        }
        let changed = self
            .0
            .execute(
                "INSERT INTO gg_grok_quota(bot,owner,day,used) VALUES(?1,?2,date('now'),1)
             ON CONFLICT(bot,owner) DO UPDATE SET
               used=CASE WHEN day<excluded.day THEN 1 ELSE used+1 END, day=excluded.day
             WHERE day<excluded.day OR (day=excluded.day AND used<?3)",
                params![r.bot, r.owner, daily_limit],
            )
            .map_err(err)?;
        Ok(changed == 1)
    }

    fn receive(&self, r: Route, text: &str) -> Result<i64> {
        self.0.query_row("INSERT INTO gg_inbox(bot,owner,body)
          SELECT ?1,?2,?3 WHERE (SELECT COUNT(*) FROM gg_inbox WHERE bot=?1 AND owner=?2 AND state='open')<100
          RETURNING id",params![r.bot,r.owner,text],|row|row.get(0)).map_err(err)
    }
    fn inbox(&self, r: Route, after: i64) -> Result<Vec<Value>> {
        let mut q = self
            .0
            .prepare(
                "SELECT id,received,body,state FROM gg_inbox
            WHERE bot=?1 AND owner=?2 AND id>?3 AND state!='sent' ORDER BY id LIMIT 20",
            )
            .map_err(err)?;
        let rows = q
            .query_map(params![r.bot, r.owner, after], |row| {
                Ok(
                    json!({"id":row.get::<_,i64>(0)?,"unix":row.get::<_,i64>(1)?,
                "text":row.get::<_,String>(2)?,"state":row.get::<_,String>(3)?}),
                )
            })
            .map_err(err)?;
        rows.map(|row| row.map_err(err)).collect()
    }
    fn counts(&self, r: Route) -> Result<Value> {
        self.0
            .query_row(
                "SELECT COUNT(*),COUNT(*) FILTER(WHERE state='open'),
            COUNT(*) FILTER(WHERE state='sent'),COUNT(*) FILTER(WHERE state='unknown')
            FROM gg_inbox WHERE bot=?1 AND owner=?2",
                params![r.bot, r.owner],
                |row| {
                    Ok(
                        json!({"received":row.get::<_,i64>(0)?,"open":row.get::<_,i64>(1)?,
                "sent":row.get::<_,i64>(2)?,"unknown":row.get::<_,i64>(3)?}),
                    )
                },
            )
            .map_err(err)
    }
    fn transition(&self, r: Route, id: i64, old: &str, new: &str) -> Result<()> {
        let n = self
            .0
            .execute(
                "UPDATE gg_inbox SET state=?5 WHERE bot=?1 AND owner=?2 AND id=?3 AND state=?4",
                params![r.bot, r.owner, id, old, new],
            )
            .map_err(err)?;
        if n != 1 {
            return Err(format!("message not found or no longer {old}"));
        }
        Ok(())
    }
    fn entry(&mut self, uin: u32, next: i32, f: &Frame) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        tx.execute(
            "INSERT INTO guestbook(target,entry) VALUES(?1,?2)",
            params![uin, f.encode().map_err(err)?],
        )
        .map_err(err)?;
        if tx
            .execute(
                "UPDATE profiles SET puls=?2 WHERE uin=?1",
                params![uin, next],
            )
            .map_err(err)?
            != 1
        {
            return Err("missing profile".into());
        }
        tx.commit().map_err(err)
    }
    fn tasks(&self) -> Result<Vec<y2k_protocol_core::Value>> {
        let mut q = self
            .0
            .prepare("SELECT post,owner FROM tasks ORDER BY rowid")
            .map_err(err)?;
        let rows = q
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<u32>>(1)?))
            })
            .map_err(err)?;
        rows.map(|row| {
            let (s, owner) = row.map_err(err)?;
            let mut post = y2k_protocol_core::json!(Frame::decode(&s).map_err(err)?);
            post["owner"] = owner.into();
            Ok(post)
        })
        .collect()
    }
    fn entries(&self) -> Result<Vec<Frame>> {
        let mut q = self
            .0
            .prepare("SELECT entry FROM guestbook ORDER BY seq DESC LIMIT 500")
            .map_err(err)?;
        let rows = q.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
        let mut entries = rows
            .map(|row| Frame::decode(&row.map_err(err)?).map_err(err))
            .collect::<Result<Vec<_>>>()?;
        entries.reverse();
        Ok(entries)
    }
    fn profiles(&self) -> Result<Vec<AgentProfile>> {
        let mut q = self
            .0
            .prepare("SELECT card,puls FROM profiles")
            .map_err(err)?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i32>(1)?)))
            .map_err(err)?;
        rows.map(|row| {
            let (card, puls) = row.map_err(err)?;
            let mut p: AgentProfile = serde_json::from_str(&card).map_err(err)?;
            p.puls = puls;
            Ok(p)
        })
        .collect()
    }
    fn save(&self, p: &AgentProfile) -> Result<()> {
        self.0
            .execute(
                "INSERT INTO profiles VALUES(?1,?2,?3)
             ON CONFLICT(uin) DO UPDATE SET card=excluded.card",
                params![p.uin, serde_json::to_string(p).map_err(err)?, p.puls],
            )
            .map_err(err)?;
        Ok(())
    }
    fn post(&self, club: &str, id: &str, min: i32, f: &Frame) -> Result<()> {
        self.0
            .execute(
                "INSERT INTO tasks(club,id,min_puls,post) VALUES(?1,?2,?3,?4)",
                params![club, id, min, f.encode().map_err(err)?],
            )
            .map_err(err)?;
        Ok(())
    }
    fn claim(&mut self, club: &str, id: &str, uin: u32, puls: i32) -> Result<bool> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let changed = tx
            .execute(
                "UPDATE tasks SET owner=?3
             WHERE club=?1 AND id=?2 AND owner IS NULL AND min_puls<=?4",
                params![club, id, uin, puls],
            )
            .map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(changed == 1)
    }
}
