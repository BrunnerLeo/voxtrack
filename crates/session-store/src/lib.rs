//! Incremental encrypted transcripts. Keep audio retention independent of history.
pub mod export;
use anyhow::{Result, ensure};
use common::{Ms, Segment};
use identity_store::{
    open_database,
    protection::{seal, unseal},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use time::{OffsetDateTime, UtcOffset};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: i64,
    pub started: i64,
    pub duration_ms: Ms,
    pub count: usize,
    pub recorded: bool,
    pub finished: bool,
}
impl Session {
    pub fn label(&self) -> String {
        let Ok(at) = OffsetDateTime::from_unix_timestamp(self.started) else {
            return format!("Session {}", self.id);
        };
        let local = at.to_offset(UtcOffset::local_offset_at(at).unwrap_or(UtcOffset::UTC));
        format!(
            "{:02} {} {}   {:02}:{:02}",
            local.day(),
            &local.month().to_string()[..3],
            local.year(),
            local.hour(),
            local.minute()
        )
    }
    pub fn file_stem(&self) -> String {
        format!("VoxTrack-{}-{}", self.started, self.id)
    }
}
pub struct Store {
    conn: Connection,
    root: PathBuf,
}
fn scope(id: i64, index: usize) -> String {
    format!("voxtrack/session/v1/{id}/{index}")
}
impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)?;
        let mut conn = open_database(&root.join("sessions.sqlite"))?;
        let tx = conn.transaction()?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            (0..=2).contains(&version),
            "Session database requires a newer VoxTrack"
        );
        if version < 1 {
            tx.execute_batch(
                "CREATE TABLE sessions(
                id INTEGER PRIMARY KEY AUTOINCREMENT, started INTEGER NOT NULL,
                duration INTEGER NOT NULL DEFAULT 0,recorded INTEGER NOT NULL DEFAULT 0);
                CREATE TABLE segments(
                session INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,payload BLOB NOT NULL,PRIMARY KEY(session,seq)) WITHOUT ROWID;
                PRAGMA user_version=1;",
            )?;
        }
        if version < 2 {
            tx.execute_batch(
                "ALTER TABLE sessions ADD COLUMN finished INTEGER NOT NULL DEFAULT 1;
                CREATE INDEX session_order ON sessions(started DESC);
                PRAGMA user_version=2;",
            )?;
        }
        tx.commit()?;
        Ok(Self {
            conn,
            root: root.into(),
        })
    }
    pub fn start(&self) -> Result<i64> {
        // Fail early if the OS account or keyring cannot protect text.
        seal(&"ready", "voxtrack/preflight")?;
        self.conn.execute(
            "INSERT INTO sessions(started,finished) VALUES (unixepoch(),0)",
            [],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn audio_path(&self, id: i64) -> PathBuf {
        self.root
            .join("recordings")
            .join(format!("session-{id}.wav"))
    }
    pub fn prepare_recording(&self, id: i64) -> Result<PathBuf> {
        let path = self.audio_path(id);
        std::fs::create_dir_all(path.parent().unwrap())?;
        ensure!(!path.exists(), "Recording file already exists");
        Ok(path)
    }
    pub fn mark_recorded(&self, id: i64) -> Result<()> {
        ensure!(self.audio_path(id).is_file(), "Recording file unavailable");
        ensure!(
            self.conn
                .execute("UPDATE sessions SET recorded=1 WHERE id=?1", [id])?
                == 1,
            "Unknown session"
        );
        Ok(())
    }
    pub fn append(&mut self, id: i64, start_index: usize, segments: &[Segment]) -> Result<()> {
        if segments.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        let next: usize = tx.query_row(
            "SELECT COALESCE(MAX(seq)+1,0) FROM segments WHERE session=?1",
            [id],
            |r| r.get(0),
        )?;
        ensure!(next == start_index, "Unexpected segment index");
        let mut end = 0;
        for (i, s) in segments.iter().enumerate() {
            let index = start_index + i;
            ensure!(s.start <= s.end, "Inverted timestamps");
            let payload = seal(s, &scope(id, index))?;
            tx.execute(
                "INSERT INTO segments VALUES (?1,?2,?3)",
                params![id, index, payload],
            )?;
            end = end.max(s.end);
        }
        ensure!(
            tx.execute(
                "UPDATE sessions SET duration=max(duration,?2) WHERE id=?1 AND finished=0",
                params![id, end]
            )? == 1,
            "Session is closed"
        );
        tx.commit()?;
        Ok(())
    }
    pub fn update(&mut self, id: i64, edits: &[(usize, Segment)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (idx, s) in edits {
            ensure!(
                s.end >= s.start && !s.text.trim().is_empty(),
                "Empty or invalid segment"
            );
            let payload = seal(s, &scope(id, *idx))?;
            ensure!(
                tx.execute(
                    "UPDATE segments SET payload=?3 WHERE session=?1 AND seq=?2",
                    params![id, *idx, payload]
                )? == 1,
                "No segment at this index"
            );
        }
        tx.commit()?;
        Ok(())
    }
    pub fn finish(&self, id: i64, elapsed: Ms) -> Result<()> {
        ensure!(
            self.conn.execute(
                "UPDATE sessions SET duration=max(duration,?2),finished=1 WHERE id=?1",
                params![id, elapsed]
            )? == 1,
            "Unknown session"
        );
        Ok(())
    }
    pub fn history(&self) -> Result<Vec<Session>> {
        let mut stmt=self.conn.prepare("SELECT id,started,duration,recorded,finished,(SELECT COUNT(*) FROM segments WHERE session=s.id) FROM sessions s ORDER BY started DESC,id DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok(Session {
                id: r.get(0)?,
                started: r.get(1)?,
                duration_ms: r.get(2)?,
                recorded: r.get(3)?,
                finished: r.get(4)?,
                count: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn load(&self, id: i64) -> Result<Vec<Segment>> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq,payload FROM segments WHERE session=?1 ORDER BY seq")?;
        let mut rows = stmt.query([id])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let seq: usize = row.get(0)?;
            ensure!(seq == out.len(), "Missing saved segment");
            let data: Vec<u8> = row.get(1)?;
            out.push(unseal(&data, &scope(id, seq))?);
        }
        Ok(out)
    }
    fn remove_audio(&self, id: i64) -> Result<()> {
        let path = self.audio_path(id);
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
        self.conn
            .execute("UPDATE sessions SET recorded=0 WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn remove(&self, id: i64) -> Result<()> {
        let recorded: bool =
            self.conn
                .query_row("SELECT recorded FROM sessions WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
        if recorded {
            self.remove_audio(id)?;
        }
        self.conn
            .execute("DELETE FROM sessions WHERE id=?1", [id])?;
        Ok(())
    }
    /// Only WAVs explicitly linked in this database are eligible. 0 means keep.
    pub fn prune_recordings(&self, days: u32) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        let cutoff = OffsetDateTime::now_utc().unix_timestamp() - i64::from(days) * 86_400;
        let mut count = 0;
        for entry in self
            .history()?
            .into_iter()
            .filter(|s| s.recorded && s.started < cutoff)
        {
            self.remove_audio(entry.id)?;
            count += 1;
        }
        Ok(count)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use common::Speaker;
    fn segment(text: &str) -> Segment {
        Segment {
            start: 75,
            end: 700,
            text: text.into(),
            speaker: Speaker::temporary(2),
            words: vec![],
        }
    }
    #[test]
    fn autosave_and_atomic_batch_correction() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(d.path()).unwrap();
        let id = s.start().unwrap();
        let original = segment("Sensitive test sentence");
        s.append(id, 0, &[original.clone(), segment("zweite")])
            .unwrap();
        assert!(s.append(id, 0, &[segment("duplicate")]).is_err());
        drop(s);
        let mut s = Store::open(d.path()).unwrap();
        assert!(!s.history().unwrap()[0].finished);
        let mut edit = original.clone();
        edit.speaker.name = "Changed".into();
        assert!(
            s.update(id, &[(0, edit.clone()), (9, edit.clone())])
                .is_err()
        );
        assert_eq!(s.load(id).unwrap()[0], original);
        s.update(id, &[(0, edit.clone()), (1, edit.clone())])
            .unwrap();
        s.finish(id, 1020).unwrap();
        assert_eq!(s.load(id).unwrap(), vec![edit; 2]);
        assert_eq!(s.history().unwrap()[0].duration_ms, 1020);
        let disk = std::fs::read(d.path().join("sessions.sqlite")).unwrap();
        assert!(!disk.windows(7).any(|s| s == b"Changed"));
        s.remove(id).unwrap();
        assert!(s.load(id).unwrap().is_empty());
    }
    #[test]
    fn retention_removes_only_managed_audio() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let id = s.start().unwrap();
        let p = s.prepare_recording(id).unwrap();
        let unrelated = p.with_file_name("other.wav");
        std::fs::write(&p, b"fixture").unwrap();
        std::fs::write(&unrelated, b"keep").unwrap();
        s.mark_recorded(id).unwrap();
        s.finish(id, 500).unwrap();
        s.conn.execute("UPDATE sessions SET started=1", []).unwrap();
        assert_eq!(s.prune_recordings(0).unwrap(), 0);
        assert_eq!(s.prune_recordings(30).unwrap(), 1);
        assert!(unrelated.is_file() && !p.exists());
        assert_eq!(s.history().unwrap().len(), 1);
    }
}
