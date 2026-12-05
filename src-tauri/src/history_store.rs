//! SQLite schema, migration, payload codec and transactional retention.
use crate::clipboard_formats::{Bundle, MAX_PAYLOAD};
use bincode::Options;
use opensill_core::settings::HistoryPolicy;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Store {
    pub(super) path: Option<PathBuf>,
    pub(super) connection: Option<Connection>,
    pub(super) applied_policy: Option<HistoryPolicy>,
}

impl Store {
    // Opening/migrating storage is separate from applying automatic retention.
    // Keep an initialized connection available even when pruning fails so
    // an explicit delete can recover the store without exposing expired data.
    pub(super) fn initialize(&mut self, policy: HistoryPolicy) -> Result<bool, String> {
        if self.connection.is_some() {
            return Ok(false);
        }
        let path = self.path.as_ref().ok_or("History unavailable")?;
        self.connection = Some(connect(path, policy)?);
        self.applied_policy = None;
        Ok(true)
    }

    pub(super) fn open(
        &mut self,
        policy: HistoryPolicy,
    ) -> Result<(&mut Connection, bool), String> {
        let mut changed = self.initialize(policy)?;
        let db = self.connection.as_mut().ok_or("History unavailable")?;
        // A failed policy update must be retried before reads expose records
        // or a new copy commits under the new retention configuration.
        if self.applied_policy != Some(policy) {
            changed = prune_transaction(db, policy)? > 0 || changed;
            self.applied_policy = Some(policy);
        }
        Ok((db, changed))
    }
}

pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub(super) fn codec() -> impl Options {
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit((MAX_PAYLOAD + 4096) as u64)
        .reject_trailing_bytes()
}

pub(super) fn connect_storage(path: &Path) -> Result<Connection, String> {
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    db.busy_timeout(std::time::Duration::from_millis(250))
        .map_err(|e| e.to_string())?;
    db.execute_batch("PRAGMA secure_delete=ON; CREATE TABLE IF NOT EXISTS history_v2(id INTEGER PRIMARY KEY AUTOINCREMENT, digest BLOB UNIQUE NOT NULL, payload BLOB NOT NULL, preview TEXT NOT NULL, kind TEXT NOT NULL, copied_at INTEGER NOT NULL); CREATE INDEX IF NOT EXISTS history_v2_time ON history_v2(copied_at);")
        .map_err(|e| e.to_string())?;
    Ok(db)
}

pub(super) fn connect(path: &Path, policy: HistoryPolicy) -> Result<Connection, String> {
    let mut db = connect_storage(path)?;
    let legacy: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='history')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if legacy {
        let tx = db.transaction().map_err(|e| e.to_string())?;
        // Retain only the selected legacy IDs, not up to 500 full text
        // payloads (128 MiB of text alone). Read and encode one item at a
        // time in the original chronological order, in the same transaction.
        let old = {
            let mut stmt = tx.prepare(
                "SELECT id FROM history WHERE copied_at>=?1 AND length(CAST(text AS BLOB))<=262144 ORDER BY copied_at DESC,id DESC LIMIT ?2"
            ).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(
                    [now() - policy.ttl_seconds(), i64::from(policy.max_items)],
                    |r| r.get::<_, i64>(0),
                )
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        {
            let mut stmt = tx
                .prepare("SELECT text,copied_at FROM history WHERE id=?1")
                .map_err(|e| e.to_string())?;
            for id in old.into_iter().rev() {
                let (text, at) = stmt
                    .query_row([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                    .map_err(|e| e.to_string())?;
                if !text.contains('\0') {
                    insert(&tx, &Bundle::text(&text), at)?;
                }
            }
        }
        tx.execute("DROP TABLE history", [])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(db)
}

// Read-only operations only check the indexed expiration predicate. The count
// and byte budgets are enforced at insertion, policy changes and maintenance.
pub(super) fn expire(db: &Connection, policy: HistoryPolicy) -> Result<usize, String> {
    let cutoff = now() - policy.ttl_seconds();
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM history_v2 WHERE copied_at<?1)",
            [cutoff],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !exists {
        return Ok(0);
    }
    db.execute("DELETE FROM history_v2 WHERE copied_at<?1", [cutoff])
        .map_err(|e| e.to_string())
}

pub(super) fn prune(db: &Connection, policy: HistoryPolicy) -> Result<usize, String> {
    let expired = expire(db, policy)?;
    // A single item larger than the entire budget can never be retained.
    // Remove it before the running sum or item-count limit can evict
    // unrelated, smaller records (including after a policy reduction).
    let oversized = db
        .execute(
            "DELETE FROM history_v2 WHERE length(payload)>?1",
            [policy.bytes()],
        )
        .map_err(|e| e.to_string())?;
    let count = db.execute(
        "DELETE FROM history_v2 WHERE id NOT IN (SELECT id FROM history_v2 ORDER BY copied_at DESC,id DESC LIMIT ?1)",
        [i64::from(policy.max_items)]
    ).map_err(|e| e.to_string())?;
    let bytes = db.execute(
        "DELETE FROM history_v2 WHERE id IN (SELECT id FROM (SELECT id,SUM(length(payload)) OVER (ORDER BY copied_at DESC,id DESC) AS total FROM history_v2) WHERE total>?1)",
        [policy.bytes()]
    ).map_err(|e| e.to_string())?;
    Ok(expired + oversized + count + bytes)
}

pub(super) fn prune_transaction(
    db: &mut Connection,
    policy: HistoryPolicy,
) -> Result<usize, String> {
    let tx = db.transaction().map_err(|e| e.to_string())?;
    let count = prune(&tx, policy)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(count)
}

pub(super) fn insert(db: &Connection, bundle: &Bundle, at: i64) -> Result<(), String> {
    bundle.validate()?;
    let bytes = codec().serialize(bundle).map_err(|e| e.to_string())?;
    // Legacy migration can encounter a matching record already stored in
    // v2. Never replace a newer copy (or its stable ID) with older data.
    let digest = Sha256::digest(&bytes).to_vec();
    let newer: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM history_v2 WHERE digest=?1 AND copied_at>=?2)",
            params![digest, at],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if newer {
        return Ok(());
    }
    insert_encoded(db, bundle, &bytes, at)
}

pub(super) fn insert_encoded(
    db: &Connection,
    bundle: &Bundle,
    bytes: &[u8],
    at: i64,
) -> Result<(), String> {
    let digest = Sha256::digest(bytes).to_vec();
    let (kind, preview) = bundle.preview();
    db.execute("DELETE FROM history_v2 WHERE digest=?1", [&digest])
        .map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO history_v2(digest,payload,preview,kind,copied_at) VALUES(?1,?2,?3,?4,?5)",
        params![digest, bytes, preview, kind, at],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) fn clear_tables(
    db: &mut Connection,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    current()?;
    let tx = db.transaction().map_err(|e| e.to_string())?;
    tx.execute_batch("DELETE FROM history_v2; DROP TABLE IF EXISTS history;")
        .map_err(|e| e.to_string())?;
    current()?;
    tx.commit().map_err(|e| e.to_string())
}
