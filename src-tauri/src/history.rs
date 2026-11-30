//! Explicitly enabled, bounded local text history. Does not open or write the OS clipboard.
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{SystemTime, UNIX_EPOCH}};
const MAX_ITEMS: i64 = 100;
const TTL: i64 = 7 * 24 * 60 * 60;
const MAX_TEXT: usize = 64 * 1024;

#[derive(Clone)]
pub struct History {
    inner: Arc<Mutex<Option<PathBuf>>>,
    enabled: Arc<AtomicBool>,
}
impl Default for History {
    fn default() -> Self { Self { inner: Arc::new(Mutex::new(None)), enabled: Arc::new(AtomicBool::new(false)) } }
}
#[derive(Serialize)]
pub struct Entry { pub id: i64, pub preview: String, pub copied_at: i64 }
fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64 }

fn connect(path: &Path) -> Result<Connection, String> {
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    db.busy_timeout(std::time::Duration::from_millis(250)).map_err(|e|e.to_string())?;
    db.execute_batch("PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT, text TEXT NOT NULL UNIQUE, copied_at INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS history_time ON history(copied_at);").map_err(|e| e.to_string())?;
    db.execute("DELETE FROM history WHERE copied_at < ?1", [now()-TTL]).map_err(|e|e.to_string())?;
    Ok(db)
}
impl History {
    pub fn init(&self, dir: PathBuf) -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        *self.inner.lock().map_err(|_| "History state poisoned")? = Some(dir.join("clipboard.sqlite3"));
        Ok(())
    }
    pub fn enabled(&self) -> bool { self.enabled.load(Ordering::Acquire) }
    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let _guard = self.inner.lock().map_err(|_| "History state poisoned")?;
        self.enabled.store(enabled, Ordering::Release);
        Ok(())
    }
    fn with_db<T>(&self, op: impl FnOnce(&mut Connection) -> Result<T,String>) -> Result<T,String> {
        let guard = self.inner.lock().map_err(|_| "History state poisoned")?;
        let path = guard.as_ref().ok_or("History unavailable")?;
        let mut db = connect(path)?;
        op(&mut db)
    }
    pub fn record(&self, text: &str) -> Result<(),String> {
        if !self.enabled() || text.trim().is_empty() || text.len() > MAX_TEXT { return Ok(()); }
        self.with_db(|db| {
            if !self.enabled() { return Ok(()); }
            let tx = db.transaction().map_err(|e|e.to_string())?;
            // Delete/reinsert to keep stable recency ordering even within a second.
            tx.execute("DELETE FROM history WHERE text=?1", [text]).map_err(|e|e.to_string())?;
            tx.execute("INSERT INTO history(text,copied_at) VALUES(?1,?2)", params![text,now()]).map_err(|e|e.to_string())?;
            tx.execute("DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY copied_at DESC,id DESC LIMIT ?1)", [MAX_ITEMS]).map_err(|e|e.to_string())?;
            tx.commit().map_err(|e|e.to_string())
        })
    }
    pub fn entries(&self) -> Result<Vec<Entry>,String> {
        self.with_db(|db| {
            let mut stmt = db.prepare("SELECT id, substr(text,1,180), copied_at FROM history ORDER BY copied_at DESC,id DESC").map_err(|e|e.to_string())?;
            let rows = stmt.query_map([], |row| Ok(Entry {id:row.get(0)?,preview:row.get(1)?,copied_at:row.get(2)?})).map_err(|e|e.to_string())?;
            rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())
        })
    }
    pub fn get(&self, id: i64) -> Result<String,String> {
        self.with_db(|db| db.query_row("SELECT text FROM history WHERE id=?1",[id],|r|r.get(0)).map_err(|e|e.to_string()))
    }
    pub fn remove(&self, id: i64) -> Result<(),String> {
        self.with_db(|db| db.execute("DELETE FROM history WHERE id=?1",[id]).map(|_|()).map_err(|e|e.to_string()))
    }
    pub fn clear(&self) -> Result<(),String> {
        self.with_db(|db| db.execute("DELETE FROM history",[]).map(|_|()).map_err(|e|e.to_string()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn history_is_opt_in_deduplicated_and_bounded() {
        let h = History::default();
        let path = std::env::temp_dir().join(format!("opensill-history-test-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        h.init(path.clone()).unwrap();
        h.record("not stored").unwrap();
        assert!(h.entries().unwrap().is_empty());
        h.set_enabled(true).unwrap();
        for i in 0..105 { h.record(&format!("value {i}")).unwrap(); }
        h.record("value 103").unwrap();
        let rows = h.entries().unwrap();
        assert_eq!(rows.len(),100);
        assert_eq!(rows[0].preview,"value 103");
        assert_eq!(h.get(rows[0].id).unwrap(),"value 103");
        h.remove(rows[0].id).unwrap();
        assert_eq!(h.entries().unwrap().len(),99);
        h.set_enabled(false).unwrap();
        h.record("not stored").unwrap();
        assert_eq!(h.entries().unwrap().len(),99);
        h.clear().unwrap();
        assert!(h.entries().unwrap().is_empty());
        std::fs::remove_dir_all(path).unwrap();
    }
}
