//! Opt-in local history of native clipboard bundles; all database work is outside clipboard lock.
use crate::clipboard_formats::{display_preview, Bundle, MAX_PAYLOAD};
use bincode::Options;
use opensill_core::settings::HistoryPolicy;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
#[path = "history_store.rs"]
mod storage;
use storage::{
    clear_tables, codec, connect, connect_storage, expire, insert, insert_encoded, now, prune,
    prune_transaction, Store,
};
#[derive(Clone, Default)]
pub struct History {
    inner: Arc<Mutex<Store>>,
    enabled: Arc<AtomicBool>,
    available: Arc<AtomicBool>,
    enable_sequence: Arc<AtomicU64>,
    generation: Arc<AtomicU64>,
    revision: Arc<AtomicU64>,
    policy: Arc<Mutex<HistoryPolicy>>,
    commit_gate: Arc<Mutex<()>>,
}
#[derive(Serialize)]
pub struct Entry {
    pub id: i64,
    pub preview: String,
    pub kind: String,
    pub copied_at: i64,
}
impl History {
    pub fn init(&self, dir: PathBuf) -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        *self.inner.lock().map_err(|_| "History unavailable")? = Store {
            path: Some(dir.join("clipboard.sqlite3")),
            ..Default::default()
        };
        self.available.store(true, Ordering::Release);
        Ok(())
    }
    pub fn start_maintenance(&self) {
        let h = self.clone();
        std::thread::spawn(move || loop {
            if let Err(e) = h.purge_existing() {
                eprintln!("Clipboard history maintenance: {e}");
            }
            std::thread::sleep(std::time::Duration::from_secs(3600));
        });
    }
    fn purge_existing(&self) -> Result<(), String> {
        let result = (|| {
            let mut store = self.inner.lock().map_err(|_| "History unavailable")?;
            self.purge_locked(&mut store)
        })();
        // A failed maintenance pass can mean expired data is still present.
        // Notify revision-based readers so they revalidate retention and hide
        // old previews when the database cannot safely serve them.
        if result.is_err() {
            self.changed();
        }
        result
    }
    fn purge_locked(&self, store: &mut Store) -> Result<(), String> {
        if store.connection.is_none() {
            let Some(path) = store.path.as_ref() else {
                return Ok(());
            };
            if !path.try_exists().map_err(|e| e.to_string())? {
                return Ok(());
            }
        }
        let policy = self.policy();
        let needs_apply = store.connection.is_none() || store.applied_policy != Some(policy);
        let (db, changed) = store.open(policy)?;
        if changed {
            self.changed();
        }
        if !needs_apply && prune_transaction(db, policy)? > 0 {
            self.changed();
        }
        Ok(())
    }
    pub fn policy(&self) -> HistoryPolicy {
        *self.policy.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn configure(&self, policy: HistoryPolicy) -> Result<(), String> {
        policy.validate()?;
        *self.policy.lock().unwrap_or_else(|e| e.into_inner()) = policy;
        self.changed();
        Ok(())
    }
    pub fn apply_policy(&self, policy: HistoryPolicy) -> Result<(), String> {
        let mut store = self.inner.lock().map_err(|_| "History unavailable")?;
        self.configure(policy)?;
        self.purge_locked(&mut store)
    }
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
    }
    pub fn available(&self) -> bool {
        self.available.load(Ordering::Acquire)
    }
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    #[cfg(test)]
    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        self.set_enabled_checked(enabled, || Ok(()))
    }
    pub fn set_enabled_checked(
        &self,
        enabled: bool,
        current: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        // Only wait for a commit already in flight, not a long history search.
        let _gate = self.commit_gate.lock().map_err(|_| "History unavailable")?;
        // Enabling recording discloses future copies to local storage. Recheck
        // after waiting for an existing commit, not just before taking the lock.
        // An explicitly requested opt-out must finish even if its window closed.
        if enabled {
            current()?;
        }
        if enabled && !self.available() {
            return Err(
                "History storage unavailable; repair settings/data directory and restart".into(),
            );
        }
        if self.enabled() != enabled {
            // The currently copied item is not a future copy. Capture this
            // baseline before opt-in becomes visible to the reader thread.
            if enabled {
                self.enable_sequence.store(
                    u64::from(crate::clipboard::sequence().unwrap_or(0)),
                    Ordering::Release,
                );
            }
            // Publish the new generation before enabling; a ticket from a
            // previous recording epoch must never become valid again.
            if !enabled {
                self.enabled.store(false, Ordering::Release);
            }
            self.generation.fetch_add(1, Ordering::AcqRel);
            if enabled {
                self.enabled.store(true, Ordering::Release);
            }
            self.changed();
        }
        Ok(())
    }
    /// Observe every known sequence, including ineligible baselines and
    /// unchanged polls. Only an independently eligible copy can get a ticket.
    pub fn recording_ticket(&self, sequence: Option<u32>, eligible: bool) -> Option<u64> {
        let generation = self.generation();
        let sequence = sequence?;
        if !self.enabled() || sequence == 0 {
            return None;
        }
        let baseline = self.enable_sequence.load(Ordering::Acquire);
        if baseline == 0 {
            // Windows can return zero when the sequence is inaccessible.
            // Conservatively establish a baseline on the first known value,
            // without recording it. Serialize with opt-in/opt-out so a late
            // observation cannot overwrite the next recording epoch.
            if let Ok(_gate) = self.commit_gate.try_lock() {
                if self.enabled()
                    && self.generation() == generation
                    && self.enable_sequence.load(Ordering::Acquire) == 0
                {
                    self.enable_sequence
                        .store(u64::from(sequence), Ordering::Release);
                }
            }
            return None;
        }
        if !eligible
            || baseline == u64::from(sequence)
            || self.generation() != generation
            || !self.enabled()
        {
            return None;
        }
        Some(generation)
    }
    fn with_db<T>(
        &self,
        op: impl FnOnce(&mut Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut store = self.inner.lock().map_err(|_| "History unavailable")?;
        let policy = self.policy();
        let (db, changed) = store.open(policy)?;
        if changed {
            self.changed();
        }
        if expire(db, policy)? > 0 {
            self.changed();
        }
        op(db)
    }
    /// Serialize a capture-policy transition with history commit. A transaction
    /// already committed precedes the transition; obsolete queued writes cannot
    /// commit after it. The callback must not acquire the history DB lock.
    pub fn capture_transition<T>(
        &self,
        change: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let _gate = self.commit_gate.lock().map_err(|_| "History unavailable")?;
        let value = change()?;
        self.generation.fetch_add(1, Ordering::AcqRel);
        Ok(value)
    }
    /// Unrelated appearance/layout changes must not cancel an in-flight
    /// history write or invalidate an otherwise valid captured selection.
    pub fn capture_transition_if<T>(
        &self,
        changed: bool,
        change: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        if changed {
            self.capture_transition(change)
        } else {
            change()
        }
    }
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn record_bundle(&self, bundle: &Bundle) -> Result<(), String> {
        self.record_generation(bundle, self.generation())
    }
    pub fn record_generation(&self, bundle: &Bundle, generation: u64) -> Result<(), String> {
        self.record_generation_if(bundle, generation, || true)
    }
    pub fn record_generation_if(
        &self,
        bundle: &Bundle,
        generation: u64,
        allowed: impl Fn() -> bool,
    ) -> Result<(), String> {
        if !allowed() || !self.enabled() || self.generation() != generation {
            return Ok(());
        }
        self.with_db(|db| {
            if !allowed() || !self.enabled() || self.generation() != generation {
                return Ok(());
            }
            let policy = self.policy();
            bundle.validate()?;
            let bytes = codec().serialize(bundle).map_err(|e| e.to_string())?;
            if bytes.len() as i64 > policy.bytes() {
                return Err("Clipboard item exceeds history storage budget".into());
            }
            let tx = db.transaction().map_err(|e| e.to_string())?;
            insert_encoded(&tx, bundle, &bytes, now())?;
            prune(&tx, policy)?;
            let _gate = self.commit_gate.lock().unwrap_or_else(|e| e.into_inner());
            if !allowed() || !self.enabled() || self.generation() != generation {
                return Ok(());
            }
            tx.commit().map_err(|e| e.to_string())?;
            self.changed();
            Ok(())
        })
    }
    pub fn entries(&self) -> Result<Vec<Entry>, String> {
        self.with_db(|db|{
        let mut stmt=db.prepare("SELECT id,preview,kind,copied_at FROM history_v2 ORDER BY copied_at DESC,id DESC").map_err(|e|e.to_string())?;
        let rows=stmt.query_map([],|r|Ok(Entry{id:r.get(0)?,preview:display_preview(&r.get::<_,String>(1)?),kind:r.get(2)?,copied_at:r.get(3)?})).map_err(|e|e.to_string())?;
        rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())
    })
    }
    /// Full text and path search on explicit request. No extra plaintext index or
    /// image decoding, and at most one bounded payload is held at a time.
    #[cfg(test)]
    pub fn search(&self, query: &str) -> Result<Vec<Entry>, String> {
        self.search_checked(query, || Ok(()))
    }
    pub fn search_checked(
        &self,
        query: &str,
        current: impl Fn() -> Result<(), String>,
    ) -> Result<Vec<Entry>, String> {
        current()?;
        let query = query.trim();
        if query.is_empty() {
            let rows = self.entries()?;
            current()?;
            return Ok(rows);
        }
        if query.len() > 1024 {
            return Err("Search query too long".into());
        }
        let needle = query.to_lowercase();
        self.with_db(|db|{
            current()?;
            // Read only compact metadata on the common preview-match path.
            // Fetch one bounded payload on demand for a full-content miss.
            let mut stmt=db.prepare("SELECT id,preview,kind,copied_at FROM history_v2 WHERE length(payload)<=?1 ORDER BY copied_at DESC,id DESC").map_err(|e|e.to_string())?;
            let mut payload=db.prepare("SELECT payload FROM history_v2 WHERE id=?1 AND length(payload)<=?2").map_err(|e|e.to_string())?;
            let mut rows=stmt.query([MAX_PAYLOAD+4096]).map_err(|e|e.to_string())?;
            let mut result=Vec::new();
            while let Some(row)=rows.next().map_err(|e|e.to_string())?{
                current()?;
                let mut entry=Entry{id:row.get(0).map_err(|e|e.to_string())?,preview:row.get(1).map_err(|e|e.to_string())?,kind:row.get(2).map_err(|e|e.to_string())?,copied_at:row.get(3).map_err(|e|e.to_string())?};
                let matched=entry.preview.to_lowercase().contains(needle.as_str())||entry.kind.to_lowercase().contains(needle.as_str());
                let found=if matched{true}else{
                    payload.query_row(params![entry.id,MAX_PAYLOAD+4096],|row|{
                        let bytes=row.get_ref(0)?.as_blob()?;
                        Ok(match codec().deserialize::<Bundle>(bytes){
                            Ok(b) if b.validate().is_ok()=>b.plain_text().is_some_and(|s|s.to_lowercase().contains(needle.as_str()))||b.files().iter().any(|p|p.to_string_lossy().to_lowercase().contains(needle.as_str())),
                            _=>false,
                        })
                    }).map_err(|e|e.to_string())?
                };
                if found{entry.preview=display_preview(&entry.preview);result.push(entry);}
            }
            current()?;
            Ok(result)
        })
    }
    pub fn get(&self, id: i64) -> Result<Bundle, String> {
        self.with_db(|db| {
            let bytes: Vec<u8> = db
                .query_row(
                    "SELECT payload FROM history_v2 WHERE id=?1 AND length(payload)<=?2",
                    params![id, MAX_PAYLOAD + 4096],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            let b: Bundle = codec().deserialize(&bytes).map_err(|e| e.to_string())?;
            b.validate()?;
            Ok(b)
        })
    }
    /// Revalidate a prepared restoration without reading or decoding the payload
    /// a second time. IDs are never reused; pruning, deduplication and clear
    /// invalidate old IDs. Do not hold the database lock across native writes.
    pub fn check_restore(&self, id: i64) -> Result<(), String> {
        self.with_db(|db| {
            let exists: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM history_v2 WHERE id=?1 AND length(payload)<=?2)",
                    params![id, MAX_PAYLOAD + 4096],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if !exists {
                return Err("History item was removed or expired; select another item".into());
            }
            Ok(())
        })
    }
    // Explicit deletion must not depend on a successful automatic retention
    // transaction, including on the first access after restart. Schema
    // initialization/migration still runs so legacy data cannot reappear.
    fn with_delete_db<T>(
        &self,
        op: impl FnOnce(&mut Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut store = self.inner.lock().map_err(|_| "History unavailable")?;
        if store.initialize(self.policy())? {
            self.changed();
        }
        op(store.connection.as_mut().ok_or("History unavailable")?)
    }
    #[cfg(test)]
    pub fn remove(&self, id: i64) -> Result<(), String> {
        self.remove_checked(id, || Ok(()))
    }
    pub fn remove_checked(
        &self,
        id: i64,
        current: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        current()?;
        self.with_delete_db(|db| {
            current()?;
            let tx = db.transaction().map_err(|e| e.to_string())?;
            let removed = tx
                .execute("DELETE FROM history_v2 WHERE id=?1", [id])
                .map_err(|e| e.to_string())?;
            current()?;
            tx.commit().map_err(|e| e.to_string())?;
            if removed > 0 {
                self.changed();
            }
            Ok(())
        })
    }
    #[cfg(test)]
    pub fn clear(&self) -> Result<(), String> {
        self.clear_checked(|| Ok(()))
    }
    pub fn clear_checked(&self, current: impl Fn() -> Result<(), String>) -> Result<(), String> {
        current()?;
        let mut store = self.inner.lock().map_err(|_| "History unavailable")?;
        current()?;
        // Full erasure does not require decoding or migrating old clipboard
        // records. Delete both schemas atomically, even after a failed migration.
        if store.connection.is_none() {
            let path = store.path.as_ref().ok_or("History unavailable")?;
            if !path.try_exists().map_err(|e| e.to_string())? {
                current()?;
                self.generation.fetch_add(1, Ordering::AcqRel);
                self.changed();
                return Ok(());
            }
            let mut db = connect_storage(path)?;
            clear_tables(&mut db, &current)?;
            store.connection = Some(db);
            store.applied_policy = None;
        } else {
            clear_tables(
                store.connection.as_mut().ok_or("History unavailable")?,
                &current,
            )?;
        }
        // Keep the database lock until queued capture tickets are revoked.
        // A rolled-back or rejected clear must not cancel unrelated captures.
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.changed();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revoked_opt_in_does_not_change_recording_epoch_and_opt_out_still_completes() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        let before = h.generation();
        let revision = h.revision();
        assert_eq!(
            h.set_enabled_checked(true, || Err("source closed".into()))
                .unwrap_err(),
            "source closed"
        );
        assert!(!h.enabled());
        assert_eq!(h.generation(), before);
        assert_eq!(h.revision(), revision);
        h.set_enabled_checked(true, || Ok(())).unwrap();
        assert!(h.enabled());
        let enabled = h.generation();
        h.set_enabled_checked(false, || {
            panic!("opt-out must not depend on window lifetime")
        })
        .unwrap();
        assert!(!h.enabled());
        assert_ne!(h.generation(), enabled);
    }
    #[test]
    fn opt_in_authorization_is_evaluated_under_commit_gate() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled_checked(true, || {
            assert!(matches!(
                h.commit_gate.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ));
            Ok(())
        })
        .unwrap();
        assert!(h.enabled());
    }
    #[test]
    fn revoked_delete_rolls_back_without_changing_revision() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text("keep")).unwrap();
        let id = h.entries().unwrap()[0].id;
        let revision = h.revision();
        let checks = std::cell::Cell::new(0);
        let result = h.remove_checked(id, || {
            checks.set(checks.get() + 1);
            if checks.get() == 3 {
                Err("closed".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), "closed");
        assert_eq!(h.revision(), revision);
        assert!(h.check_restore(id).is_ok());
        h.remove_checked(id, || Ok(())).unwrap();
        assert!(h.check_restore(id).is_err());
    }
    #[test]
    fn revoked_clear_preserves_records_and_capture_generation() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text("keep")).unwrap();
        let generation = h.generation();
        let revision = h.revision();
        let checks = std::cell::Cell::new(0);
        let result = h.clear_checked(|| {
            checks.set(checks.get() + 1);
            if checks.get() == 4 {
                Err("closed".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), "closed");
        assert_eq!(h.generation(), generation);
        assert_eq!(h.revision(), revision);
        assert_eq!(h.entries().unwrap().len(), 1);
        h.clear_checked(|| Ok(())).unwrap();
        assert!(h.entries().unwrap().is_empty());
        assert_ne!(h.generation(), generation);
    }
    #[test]
    fn clear_without_database_does_not_create_one() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        let generation = h.generation();
        h.clear().unwrap();
        assert_ne!(generation, h.generation());
        assert!(!d.path().join("clipboard.sqlite3").exists());
    }
    #[test]
    fn clear_can_erase_unmigratable_legacy_records() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("clipboard.sqlite3");
        let db = connect_storage(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE history(id INTEGER PRIMARY KEY, text TEXT, copied_at INTEGER);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO history(text,copied_at) VALUES(CAST(X'FF' AS TEXT),?1)",
            [now()],
        )
        .unwrap();
        insert(&db, &Bundle::text("current"), now()).unwrap();
        drop(db);
        let h = History::default();
        h.init(d.path().into()).unwrap();
        assert!(h.entries().is_err());
        h.clear().unwrap();
        assert!(h.entries().unwrap().is_empty());
        let db = Connection::open(path).unwrap();
        let legacy: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='history'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(legacy, 0);
    }
    #[test]
    fn history_opt_in_and_dedup() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.record_bundle(&Bundle::text("secret")).unwrap();
        assert!(h.entries().unwrap().is_empty());
        h.set_enabled(true).unwrap();
        for i in 0..105 {
            h.record_bundle(&Bundle::text(&format!("value {i}")))
                .unwrap();
        }
        h.record_bundle(&Bundle::text("value 103")).unwrap();
        let rows = h.entries().unwrap();
        assert_eq!(rows.len(), 100);
        assert_eq!(rows[0].preview, "value 103");
        assert_eq!(
            h.get(rows[0].id).unwrap().plain_text().as_deref(),
            Some("value 103")
        );
        h.remove(rows[0].id).unwrap();
        assert_eq!(h.entries().unwrap().len(), 99);
        h.set_enabled(false).unwrap();
        h.record_bundle(&Bundle::text("secret")).unwrap();
        assert_eq!(h.entries().unwrap().len(), 99);
        let generation = h.generation();
        h.clear().unwrap();
        h.set_enabled(true).unwrap();
        h.record_generation(&Bundle::text("stale"), generation)
            .unwrap();
        assert!(h.entries().unwrap().is_empty());
    }
}

#[cfg(test)]
mod retention_tests {
    use super::*;
    #[test]
    fn migration_preserves_newer_existing_duplicate() {
        let d = tempfile::tempdir().unwrap();
        let db = connect_storage(&d.path().join("clipboard.sqlite3")).unwrap();
        let at = now();
        insert(&db, &Bundle::text("duplicate"), at).unwrap();
        let id: i64 = db
            .query_row("SELECT id FROM history_v2", [], |r| r.get(0))
            .unwrap();
        db.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL UNIQUE,copied_at INTEGER NOT NULL);").unwrap();
        db.execute(
            "INSERT INTO history(text,copied_at) VALUES(?1,?2)",
            params!["duplicate", at - 60],
        )
        .unwrap();
        db.execute(
            "INSERT INTO history(text,copied_at) VALUES(?1,?2)",
            params!["distinct", at - 120],
        )
        .unwrap();
        drop(db);
        let h = History::default();
        h.init(d.path().into()).unwrap();
        let rows = h.entries().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, id);
        assert_eq!(rows[0].copied_at, at);
        assert_eq!(rows[0].preview, "duplicate");
        assert_eq!(rows[1].preview, "distinct");
    }
    #[test]
    fn legacy_migration_preserves_order_and_rolls_back_after_late_invalid_row() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("clipboard.sqlite3");
        let db = connect_storage(&path).unwrap();
        db.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL UNIQUE,copied_at INTEGER NOT NULL);").unwrap();
        let at = now();
        for n in 0..12 {
            db.execute(
                "INSERT INTO history(text,copied_at) VALUES(?1,?2)",
                params![format!("item {n}"), at],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO history(text,copied_at) VALUES(CAST(X'FF' AS TEXT),?1)",
            [at],
        )
        .unwrap();
        drop(db);
        let policy = HistoryPolicy {
            max_items: 10,
            ..Default::default()
        };
        assert!(connect(&path, policy).is_err());
        let db = Connection::open(&path).unwrap();
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM history_v2", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 13);
        db.execute("DELETE FROM history WHERE id=13", []).unwrap();
        drop(db);
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.configure(policy).unwrap();
        let expected = (2..12)
            .rev()
            .map(|n| format!("item {n}"))
            .collect::<Vec<_>>();
        let rows = h.entries().unwrap();
        assert_eq!(
            rows.into_iter().map(|r| r.preview).collect::<Vec<_>>(),
            expected
        );
    }
    #[test]
    fn migrate_legacy_and_expire() {
        let d = tempfile::tempdir().unwrap();
        let db = Connection::open(d.path().join("clipboard.sqlite3")).unwrap();
        db.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL UNIQUE,copied_at INTEGER NOT NULL);").unwrap();
        db.execute(
            "INSERT INTO history(text,copied_at) VALUES(?1,?2)",
            params!["fresh", now()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO history(text,copied_at) VALUES(?1,?2)",
            params![
                "expired",
                now() - HistoryPolicy::default().ttl_seconds() - 1
            ],
        )
        .unwrap();
        drop(db);
        let h = History::default();
        h.init(d.path().into()).unwrap();
        let rows = h.entries().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].preview, "fresh");
        assert_eq!(
            h.get(rows[0].id).unwrap().plain_text().as_deref(),
            Some("fresh")
        );
        assert_eq!(h.entries().unwrap().len(), 1);
    }
    #[test]
    fn rich_format_roundtrip() {
        use crate::clipboard_formats::{Format, Part};
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        let mut bundle = Bundle::text("bold");
        bundle.parts.push(Part {
            format: Format::Html,
            bytes: b"<b>bold</b>".to_vec(),
        });
        h.record_bundle(&bundle).unwrap();
        let row = h.entries().unwrap().remove(0);
        assert_eq!(row.kind, "rich text");
        assert_eq!(h.get(row.id).unwrap(), bundle);
    }
}

#[cfg(test)]
mod configurable_tests {
    use super::*;
    fn max_bundle() -> Bundle {
        use crate::clipboard_formats::{Format, Part};
        // Encoding overhead makes a maximum raw bundle larger than 8 MiB.
        Bundle {
            parts: vec![Part {
                format: Format::Png,
                bytes: vec![1; MAX_PAYLOAD],
            }],
        }
    }
    #[test]
    fn oversized_item_cannot_evict_unrelated_history() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.apply_policy(HistoryPolicy {
            max_megabytes: 8,
            ..Default::default()
        })
        .unwrap();
        h.record_bundle(&Bundle::text("keep")).unwrap();
        assert!(h
            .record_bundle(&max_bundle())
            .unwrap_err()
            .contains("budget"));
        assert_eq!(
            h.entries()
                .unwrap()
                .iter()
                .map(|e| e.preview.as_str())
                .collect::<Vec<_>>(),
            vec!["keep"]
        );
    }
    #[test]
    fn reducing_budget_removes_oversized_newest_item_before_cumulative_prune() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text("keep")).unwrap();
        h.record_bundle(&max_bundle()).unwrap();
        assert_eq!(h.entries().unwrap().len(), 2);
        h.apply_policy(HistoryPolicy {
            max_megabytes: 8,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            h.entries()
                .unwrap()
                .iter()
                .map(|e| e.preview.as_str())
                .collect::<Vec<_>>(),
            vec!["keep"]
        );
    }
    #[test]
    fn reducing_policy_prunes_existing_records() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        for i in 0..15 {
            h.record_bundle(&Bundle::text(&format!("item {i}")))
                .unwrap();
        }
        let p = HistoryPolicy {
            max_items: 10,
            ..Default::default()
        };
        h.apply_policy(p).unwrap();
        assert_eq!(h.entries().unwrap().len(), 10);
        assert_eq!(h.entries().unwrap()[0].preview, "item 14");
        assert!(h.apply_policy(HistoryPolicy { max_items: 0, ..p }).is_err());
        assert_eq!(h.policy(), p);
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    #[test]
    fn cancelled_search_returns_no_partial_results_and_releases_database() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        for n in 0..5 {
            h.record_bundle(&Bundle::text(&format!("item {n}")))
                .unwrap();
        }
        let calls = std::cell::Cell::new(0);
        assert_eq!(
            h.search_checked("item", || {
                calls.set(calls.get() + 1);
                if calls.get() >= 4 {
                    Err("Search cancelled".into())
                } else {
                    Ok(())
                }
            })
            .err()
            .as_deref(),
            Some("Search cancelled")
        );
        assert_eq!(h.entries().unwrap().len(), 5);
        assert_eq!(h.search("item").unwrap().len(), 5);
        assert!(h.search_checked("", || Err("closed".into())).is_err());
    }
    #[test]
    fn old_database_preview_is_normalized_without_changing_original_or_full_search() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        let original = "hello\n\u{202e}world";
        h.record_bundle(&Bundle::text(original)).unwrap();
        let id = h.entries().unwrap()[0].id;
        {
            let store = h.inner.lock().unwrap();
            store
                .connection
                .as_ref()
                .unwrap()
                .execute(
                    "UPDATE history_v2 SET preview=?1 WHERE id=?2",
                    params![original, id],
                )
                .unwrap();
        }
        assert_eq!(h.entries().unwrap()[0].preview, "hello world");
        assert_eq!(h.search("world").unwrap()[0].preview, "hello world");
        assert_eq!(h.get(id).unwrap().plain_text().as_deref(), Some(original));
    }
    #[test]
    fn full_text_beyond_preview_and_case_insensitive() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text(&format!("{} УНИКАЛЬНЫЙ", "a".repeat(200))))
            .unwrap();
        h.record_bundle(&Bundle::text("unrelated")).unwrap();
        assert_eq!(h.search("уникальный").unwrap().len(), 1);
        assert!(h.search("missing").unwrap().is_empty());
        assert_eq!(h.search("").unwrap().len(), 2);
    }
}

#[cfg(test)]
mod policy_generation_tests {
    use super::*;
    #[test]
    fn obsolete_policy_rejects_pending_write() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        let g = h.generation();
        h.record_generation_if(&Bundle::text("obsolete"), g, || false)
            .unwrap();
        assert!(h.entries().unwrap().is_empty());
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    #[test]
    fn opt_out_maintenance_does_not_create_database() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.purge_existing().unwrap();
        assert!(!d.path().join("clipboard.sqlite3").exists());
    }
    #[test]
    fn failed_expiration_maintenance_invalidates_reader_revision() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text("expired")).unwrap();
        let before = h.revision();
        {
            let store = h.inner.lock().unwrap();
            let db = store.connection.as_ref().unwrap();
            db.execute(
                "UPDATE history_v2 SET copied_at=?1",
                [now() - h.policy().ttl_seconds() - 1],
            )
            .unwrap();
            db.execute_batch("CREATE TRIGGER reject_expiry BEFORE DELETE ON history_v2 BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        }
        assert!(h.purge_existing().is_err());
        assert_ne!(h.revision(), before);
        assert!(h.entries().is_err());
        {
            let store = h.inner.lock().unwrap();
            store
                .connection
                .as_ref()
                .unwrap()
                .execute_batch("DROP TRIGGER reject_expiry;")
                .unwrap();
        }
        h.purge_existing().unwrap();
        assert!(h.entries().unwrap().is_empty());
    }
    #[test]
    fn idle_reads_and_maintenance_do_not_change_revision() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text("value")).unwrap();
        let revision = h.revision();
        assert_eq!(h.entries().unwrap().len(), 1);
        assert_eq!(h.search("value").unwrap().len(), 1);
        h.purge_existing().unwrap();
        assert_eq!(h.revision(), revision);
        h.with_db(|db| {
            db.execute(
                "UPDATE history_v2 SET copied_at=?1",
                [now() - h.policy().ttl_seconds() - 1],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .unwrap();
        assert!(h.entries().unwrap().is_empty());
        assert_ne!(h.revision(), revision);
    }
    #[test]
    fn recording_toggle_does_not_wait_for_database_read_lock() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        let _store = h.inner.lock().unwrap();
        h.set_enabled(true).unwrap();
        assert!(h.enabled());
        h.set_enabled(false).unwrap();
        assert!(!h.enabled());
    }
}

#[cfg(test)]
mod transition_tests {
    use super::*;
    #[test]
    fn unrelated_settings_save_does_not_invalidate_pending_history() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        let g = h.generation();
        assert_eq!(h.capture_transition_if(false, || Ok(42)).unwrap(), 42);
        assert_eq!(h.generation(), g);
        h.record_generation(&Bundle::text("pending"), g).unwrap();
        assert_eq!(h.entries().unwrap().len(), 1);
        h.capture_transition_if(true, || Ok(())).unwrap();
        h.record_generation(&Bundle::text("stale"), g).unwrap();
        assert_eq!(h.entries().unwrap().len(), 1);
    }
    #[test]
    fn capture_transition_invalidates_queued_records_only_after_success() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        let g = h.generation();
        assert!(h
            .capture_transition(|| Err::<(), _>("save failed".into()))
            .is_err());
        assert_eq!(h.generation(), g);
        h.capture_transition(|| Ok(())).unwrap();
        assert_ne!(h.generation(), g);
        h.record_generation(&Bundle::text("obsolete"), g).unwrap();
        h.record_bundle(&Bundle::text("new")).unwrap();
        assert_eq!(
            h.entries()
                .unwrap()
                .iter()
                .map(|e| e.preview.as_str())
                .collect::<Vec<_>>(),
            vec!["new"]
        );
    }
}

#[cfg(test)]
mod unavailable_tests {
    use super::*;
    #[test]
    fn unavailable_store_cannot_enable_recording_or_create_database() {
        let h = History::default();
        assert!(!h.available());
        assert!(h.set_enabled(true).is_err());
        assert!(!h.enabled());
        h.set_enabled(false).unwrap();
        assert!(h.entries().is_err());
        h.purge_existing().unwrap();
        let d = tempfile::tempdir().unwrap();
        h.init(d.path().into()).unwrap();
        assert!(h.available());
        h.set_enabled(true).unwrap();
        assert!(h.enabled());
    }
}

#[cfg(test)]
mod failed_retention_tests {
    use super::*;
    #[test]
    fn failed_cleanup_is_retried_before_history_is_exposed() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        for i in 0..15 {
            h.record_bundle(&Bundle::text(&format!("value {i}")))
                .unwrap();
        }
        {
            let store = h.inner.lock().unwrap();
            store.connection.as_ref().unwrap().execute_batch("CREATE TRIGGER reject_cleanup BEFORE DELETE ON history_v2 BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        }
        let policy = HistoryPolicy {
            max_items: 10,
            ..Default::default()
        };
        assert!(h.apply_policy(policy).is_err());
        assert_eq!(h.policy(), policy);
        assert!(h.entries().is_err());
        {
            let store = h.inner.lock().unwrap();
            let db = store.connection.as_ref().unwrap();
            let count: i64 = db
                .query_row("SELECT COUNT(*) FROM history_v2", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 15);
            db.execute_batch("DROP TRIGGER reject_cleanup;").unwrap();
        }
        assert_eq!(h.entries().unwrap().len(), 10);
        assert_eq!(h.inner.lock().unwrap().applied_policy, Some(policy));
    }
}

#[cfg(test)]
mod explicit_delete_tests {
    use super::*;
    #[test]
    fn initial_retention_failure_does_not_block_explicit_deletion() {
        let d = tempfile::tempdir().unwrap();
        let db_path = d.path().join("clipboard.sqlite3");
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        for i in 0..15 {
            h.record_bundle(&Bundle::text(&format!("value {i}")))
                .unwrap();
        }
        let id = h.entries().unwrap()[0].id;
        drop(h);
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch("CREATE TRIGGER reject_cleanup BEFORE DELETE ON history_v2 WHEN OLD.preview='value 0' BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        drop(db);
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.configure(HistoryPolicy {
            max_items: 10,
            ..Default::default()
        })
        .unwrap();
        // Direct deletion must work even before any list/maintenance call.
        h.remove(id).unwrap();
        assert!(h.entries().is_err());
        {
            let store = h.inner.lock().unwrap();
            assert!(store.applied_policy.is_none());
            let db = store.connection.as_ref().unwrap();
            let count: i64 = db
                .query_row("SELECT COUNT(*) FROM history_v2", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 14);
            db.execute_batch("DROP TRIGGER reject_cleanup").unwrap();
        }
        assert_eq!(h.entries().unwrap().len(), 10);
    }
    #[test]
    fn explicit_deletion_can_recover_from_failed_retention() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        for i in 0..15 {
            h.record_bundle(&Bundle::text(&format!("value {i}")))
                .unwrap();
        }
        let rows = h.entries().unwrap();
        {
            let store = h.inner.lock().unwrap();
            store.connection.as_ref().unwrap().execute_batch("CREATE TRIGGER reject_cleanup BEFORE DELETE ON history_v2 WHEN OLD.preview='value 0' BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        }
        let policy = HistoryPolicy {
            max_items: 10,
            ..Default::default()
        };
        assert!(h.apply_policy(policy).is_err());
        assert!(h.entries().is_err());
        h.remove(rows[0].id).unwrap();
        {
            let store = h.inner.lock().unwrap();
            let db = store.connection.as_ref().unwrap();
            let count: i64 = db
                .query_row("SELECT COUNT(*) FROM history_v2", [], |row| row.get(0))
                .unwrap();
            assert_eq!(count, 14);
            // Simulate a transient retention failure rather than a database
            // that refuses all deletions; clear should bypass pending pruning.
            db.execute_batch("DROP TRIGGER reject_cleanup;").unwrap();
        }
        let generation = h.generation();
        h.clear().unwrap();
        h.record_generation(&Bundle::text("obsolete"), generation)
            .unwrap();
        assert!(h.entries().unwrap().is_empty());
    }
}

#[cfg(test)]
mod recording_baseline_tests {
    use super::*;
    #[test]
    fn ineligible_observation_establishes_missing_baseline_without_losing_next_copy() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.enable_sequence.store(0, Ordering::Release);
        assert_eq!(h.recording_ticket(None, false), None);
        assert_eq!(h.recording_ticket(Some(42), false), None);
        assert_eq!(h.enable_sequence.load(Ordering::Acquire), 42);
        assert_eq!(h.recording_ticket(Some(42), true), None);
        assert_eq!(h.recording_ticket(Some(43), true), Some(h.generation()));
        assert_eq!(h.recording_ticket(Some(44), false), None);
        h.set_enabled(false).unwrap();
        assert_eq!(h.recording_ticket(Some(45), true), None);
    }
    #[test]
    fn opt_in_baseline_is_not_recordable() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        assert_eq!(h.recording_ticket(Some(43), true), None);
        h.set_enabled(true).unwrap();
        h.enable_sequence.store(42, Ordering::Release);
        assert_eq!(h.recording_ticket(Some(42), true), None);
        assert_eq!(h.recording_ticket(None, true), None);
        assert_eq!(h.recording_ticket(Some(43), true), Some(h.generation()));
        h.set_enabled(false).unwrap();
        assert_eq!(h.recording_ticket(Some(43), true), None);
        h.set_enabled(true).unwrap();
        h.enable_sequence.store(0, Ordering::Release);
        assert_eq!(h.recording_ticket(None, true), None);
        assert_eq!(h.recording_ticket(Some(44), true), None);
        assert_eq!(h.recording_ticket(Some(44), true), None);
        assert_eq!(h.recording_ticket(Some(45), true), Some(h.generation()));
    }
}

#[cfg(test)]
mod restore_review_tests {
    use super::*;
    #[test]
    fn restoration_is_revoked_by_deletion_deduplication_expiry_and_clear() {
        let d = tempfile::tempdir().unwrap();
        let h = History::default();
        h.init(d.path().into()).unwrap();
        h.set_enabled(true).unwrap();
        h.record_bundle(&Bundle::text("value")).unwrap();
        let first = h.entries().unwrap()[0].id;
        let prepared = h.get(first).unwrap();
        assert!(h.check_restore(first).is_ok());
        h.record_bundle(&prepared).unwrap();
        let second = h.entries().unwrap()[0].id;
        assert_ne!(first, second);
        assert!(h.check_restore(first).is_err());
        assert!(h.check_restore(second).is_ok());
        h.remove(second).unwrap();
        assert!(h.check_restore(second).is_err());
        h.record_bundle(&prepared).unwrap();
        let third = h.entries().unwrap()[0].id;
        h.with_db(|db| {
            db.execute(
                "UPDATE history_v2 SET copied_at=?1 WHERE id=?2",
                params![now() - h.policy().ttl_seconds() - 1, third],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .unwrap();
        assert!(h.check_restore(third).is_err());
        h.record_bundle(&prepared).unwrap();
        let last = h.entries().unwrap()[0].id;
        h.clear().unwrap();
        assert!(h.check_restore(last).is_err());
    }
}
