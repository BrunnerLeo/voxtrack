//! Profiles and enrollment samples are encrypted as one unit per profile.
pub mod protection;
use anyhow::{Context, Result, ensure};
use common::ProfileId;
use face_recognition::{Embedding, MAX_SAMPLES, MIN_SAMPLES, Profile, consistent};
use protection::{seal, unseal};
use rusqlite::{Connection, params};
use std::{path::Path, time::Duration};

pub fn open_database(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(3))?;
    conn.execute_batch(
        "PRAGMA secure_delete=ON; PRAGMA journal_mode=DELETE;
        PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;
        PRAGMA trusted_schema=OFF;",
    )?;
    Ok(conn)
}

pub fn valid_name(input: &str) -> Result<String> {
    let name = input.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control),
        "Enter a name between 1 and 80 characters without line breaks"
    );
    Ok(name.to_owned())
}
pub struct Store {
    conn: Connection,
}
fn scope(id: ProfileId) -> String {
    format!("voxtrack/profile/sface-2021dec/v1/{id}")
}
fn read(conn: &Connection, id: ProfileId) -> Result<Profile> {
    let encrypted: Vec<u8> =
        conn.query_row("SELECT payload FROM profiles WHERE id=?1", [id], |row| {
            row.get(0)
        })?;
    let profile: Profile = unseal(&encrypted, &scope(id))
        .context("Could not unlock participant with this OS account")?;
    ensure!(
        profile.id == id
            && (MIN_SAMPLES..=MAX_SAMPLES).contains(&profile.samples.len())
            && profile.samples.iter().all(Embedding::valid),
        "Invalid profile data"
    );
    Ok(profile)
}
fn save(conn: &Connection, p: &Profile) -> Result<()> {
    let sealed = seal(p, &scope(p.id))?;
    ensure!(
        conn.execute(
            "UPDATE profiles SET payload=?2 WHERE id=?1",
            params![p.id, sealed]
        )? == 1,
        "Participant missing"
    );
    Ok(())
}
fn add_samples(p: &mut Profile, samples: Vec<Embedding>, consent: bool) -> Result<()> {
    ensure!(consent, "Consent is required before enrollment");
    ensure!(
        samples.len() >= MIN_SAMPLES,
        "At least {MIN_SAMPLES} samples are required"
    );
    ensure!(
        p.samples.len() + samples.len() <= MAX_SAMPLES,
        "Profile already has the maximum number of samples"
    );
    for sample in samples {
        ensure!(
            sample.valid() && consistent(&p.samples, &sample),
            "Samples are inconsistent. Enroll a single face."
        );
        p.samples.push(sample);
    }
    Ok(())
}
impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)?;
        let mut conn = open_database(&root.join("participants.sqlite"))?;
        let tx = conn.transaction()?;
        let schema: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            (0..=2).contains(&schema),
            "Profile database requires a newer VoxTrack"
        );
        if schema < 1 {
            tx.execute_batch("CREATE TABLE profiles(id INTEGER PRIMARY KEY AUTOINCREMENT, payload BLOB NOT NULL); PRAGMA user_version=1;")?;
        }
        if schema < 2 {
            tx.execute_batch(
                "ALTER TABLE profiles ADD COLUMN consent_utc INTEGER; PRAGMA user_version=2;",
            )?;
        }
        tx.commit()?;
        Ok(Self { conn })
    }
    pub fn list(&self) -> Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare("SELECT id FROM profiles ORDER BY id")?;
        let mut profiles = Vec::new();
        for row in stmt.query_map([], |r| r.get(0))? {
            profiles.push(read(&self.conn, row?)?);
        }
        Ok(profiles)
    }
    pub fn enroll(
        &mut self,
        name: &str,
        samples: Vec<Embedding>,
        consent: bool,
    ) -> Result<ProfileId> {
        let mut profile = Profile {
            id: 0,
            name: valid_name(name)?,
            enabled: true,
            samples: vec![],
        };
        add_samples(&mut profile, samples, consent)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO profiles(payload,consent_utc) VALUES (X'',unixepoch())",
            [],
        )?;
        profile.id = tx.last_insert_rowid();
        save(&tx, &profile)?;
        tx.commit()?;
        Ok(profile.id)
    }
    pub fn append(&mut self, id: ProfileId, samples: Vec<Embedding>, consent: bool) -> Result<()> {
        let tx = self.conn.transaction()?;
        let mut profile = read(&tx, id)?;
        add_samples(&mut profile, samples, consent)?;
        save(&tx, &profile)?;
        tx.execute(
            "UPDATE profiles SET consent_utc=unixepoch() WHERE id=?1",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn edit(&mut self, id: ProfileId, name: &str, enabled: bool) -> Result<()> {
        let tx = self.conn.transaction()?;
        let mut p = read(&tx, id)?;
        p.name = valid_name(name)?;
        p.enabled = enabled;
        save(&tx, &p)?;
        tx.commit()?;
        Ok(())
    }
    pub fn remove(&self, id: ProfileId) -> Result<()> {
        ensure!(
            self.conn
                .execute("DELETE FROM profiles WHERE id=?1", [id])?
                == 1,
            "No such participant"
        );
        Ok(())
    }
    pub fn clear(&self) -> Result<()> {
        self.conn.execute("DELETE FROM profiles", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use face_recognition::{DIM, identify};
    fn samples() -> Vec<Embedding> {
        let mut v = vec![0.; DIM];
        v[3] = 0.843;
        v[29] = 0.21;
        vec![Embedding::from_values(v).unwrap(); MIN_SAMPLES]
    }
    #[test]
    fn consent_and_persistence_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path()).unwrap();
        assert!(s.enroll("Test", samples(), false).is_err());
        assert!(s.enroll(" ", samples(), true).is_err());
        assert!(s.enroll("Test", vec![], true).is_err());
        let id = s.enroll("Secret Person", samples(), true).unwrap();
        s.append(id, samples(), true).unwrap();
        drop(s);
        let disk = std::fs::read(dir.path().join("participants.sqlite")).unwrap();
        assert!(!disk.windows(13).any(|w| w == b"Secret Person"));
        let mut s = Store::open(dir.path()).unwrap();
        let profiles = s.list().unwrap();
        assert_eq!(profiles[0].samples.len(), MIN_SAMPLES * 2);
        assert_eq!(identify(&samples()[0], &profiles, 0.52).unwrap().id, id);
        s.edit(id, "New Name", false).unwrap();
        let profiles = s.list().unwrap();
        assert_eq!(profiles[0].name, "New Name");
        assert!(!profiles[0].enabled);
        s.remove(id).unwrap();
        assert!(s.list().unwrap().is_empty());
        let next = s.enroll("Test", samples(), true).unwrap();
        assert_ne!(id, next);
        s.clear().unwrap();
        drop(s);
        assert!(Store::open(dir.path()).unwrap().list().unwrap().is_empty());
    }
    #[test]
    fn migration_keeps_protected_rows_and_rejects_future_schemas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("participants.sqlite");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE profiles(id INTEGER PRIMARY KEY AUTOINCREMENT,payload BLOB NOT NULL); PRAGMA user_version=1;").unwrap();
        let p = Profile {
            id: 5,
            name: "Test".into(),
            enabled: true,
            samples: samples(),
        };
        conn.execute(
            "INSERT INTO profiles VALUES (5,?1)",
            [seal(&p, &scope(5)).unwrap()],
        )
        .unwrap();
        drop(conn);
        let s = Store::open(dir.path()).unwrap();
        assert_eq!(s.list().unwrap()[0].id, 5);
        s.conn.pragma_update(None, "user_version", 9).unwrap();
        drop(s);
        assert!(Store::open(dir.path()).is_err());
    }
}
