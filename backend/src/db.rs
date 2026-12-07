use crate::runner::Report;
use anyhow::Result;
use rusqlite::Connection;
use std::sync::Mutex;

pub struct Db(Mutex<Connection>);

impl Db {
    pub fn open(path: &str) -> Result<Self> {
        let c = if path == ":memory:" { Connection::open_in_memory()? } else { Connection::open(path)? };
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS tests (
               id TEXT PRIMARY KEY, started_ms INTEGER NOT NULL, report TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS tests_started ON tests(started_ms DESC);",
        )?;
        Ok(Db(Mutex::new(c)))
    }

    pub fn insert(&self, r: &Report) -> Result<()> {
        let c = self.0.lock().unwrap();
        c.execute(
            "INSERT OR REPLACE INTO tests (id, started_ms, report) VALUES (?1, ?2, ?3)",
            (&r.id, r.started_ms, serde_json::to_string(r)?),
        )?;
        Ok(())
    }

    pub fn list(&self, limit: u32) -> Result<Vec<Report>> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT report FROM tests ORDER BY started_ms DESC LIMIT ?1")?;
        let rows = st.query_map([limit], |row| row.get::<_, String>(0))?;
        let mut out = vec![];
        for r in rows {
            out.push(serde_json::from_str(&r?)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::Baseline;

    fn rep(id: &str, started: i64) -> Report {
        Report {
            id: id.into(),
            command: "c".into(),
            started_ms: started,
            finished_ms: started + 1,
            outcome: "passed".into(),
            verdict: None,
            baseline: Baseline::default(),
            min_voltage: None,
            avg_load: None,
            sag_v: None,
            sag_pct_full_load: None,
            duration_s: 1.0,
            recovery_s: None,
            recovered: true,
            health: Some(90),
            note: None,
            samples: vec![],
        }
    }

    #[test]
    fn newest_first_and_persistent() {
        let path = std::env::temp_dir().join(format!("nups-test-{}.db", uuid::Uuid::new_v4()));
        let p = path.to_str().unwrap();
        {
            let db = Db::open(p).unwrap();
            db.insert(&rep("a", 1)).unwrap();
            db.insert(&rep("b", 2)).unwrap();
        }
        let db = Db::open(p).unwrap();
        let l = db.list(10).unwrap();
        assert_eq!(l.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        std::fs::remove_file(path).ok();
    }
}
