//! Opt-in local history of native clipboard bundles; all database work is outside clipboard lock.
use rusqlite::{params,Connection};
use serde::Serialize;
use sha2::{Digest,Sha256};
use bincode::Options;
use crate::clipboard_formats::{Bundle,MAX_PAYLOAD};
use std::{path::{Path,PathBuf},sync::{Arc,Mutex,atomic::{AtomicBool,AtomicU64,Ordering}},time::{SystemTime,UNIX_EPOCH}};
const MAX_ITEMS:i64=100;
const TTL:i64=7*24*60*60;
const MAX_DB_BYTES:i64=64*1024*1024;
#[derive(Clone,Default)]
pub struct History{inner:Arc<Mutex<Option<PathBuf>>>,enabled:Arc<AtomicBool>,generation:Arc<AtomicU64>,revision:Arc<AtomicU64>}
#[derive(Serialize)]
pub struct Entry{pub id:i64,pub preview:String,pub kind:String,pub copied_at:i64}
fn now()->i64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64}
fn codec()->impl Options{bincode::DefaultOptions::new().with_fixint_encoding().with_limit((MAX_PAYLOAD+4096) as u64).reject_trailing_bytes()}
fn connect(path:&Path)->Result<Connection,String>{
    let mut db=Connection::open(path).map_err(|e|e.to_string())?;
    db.busy_timeout(std::time::Duration::from_millis(250)).map_err(|e|e.to_string())?;
    db.execute_batch("PRAGMA secure_delete=ON; CREATE TABLE IF NOT EXISTS history_v2(id INTEGER PRIMARY KEY AUTOINCREMENT, digest BLOB UNIQUE NOT NULL, payload BLOB NOT NULL, preview TEXT NOT NULL, kind TEXT NOT NULL, copied_at INTEGER NOT NULL); CREATE INDEX IF NOT EXISTS history_v2_time ON history_v2(copied_at);").map_err(|e|e.to_string())?;
    let legacy:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='history')",[],|r|r.get(0)).map_err(|e|e.to_string())?;
    if legacy{
        let tx=db.transaction().map_err(|e|e.to_string())?;
        let old={let mut stmt=tx.prepare("SELECT text,copied_at FROM history WHERE copied_at>=?1 AND length(CAST(text AS BLOB))<=262144 ORDER BY copied_at DESC,id DESC LIMIT 100").map_err(|e|e.to_string())?;
            let rows=stmt.query_map([now()-TTL],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).map_err(|e|e.to_string())?;
            rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?};
        for(text,at)in old.into_iter().rev(){if !text.contains('\0'){insert(&tx,&Bundle::text(&text),at)?;}}
        tx.execute("DROP TABLE history",[]).map_err(|e|e.to_string())?;
        tx.commit().map_err(|e|e.to_string())?;
    }
    db.execute("DELETE FROM history_v2 WHERE copied_at<?1",[now()-TTL]).map_err(|e|e.to_string())?;
    Ok(db)
}
fn insert(db:&Connection,bundle:&Bundle,at:i64)->Result<(),String>{
    bundle.validate()?;
    let bytes=codec().serialize(bundle).map_err(|e|e.to_string())?;
    let digest=Sha256::digest(&bytes).to_vec();
    let(kind,preview)=bundle.preview();
    db.execute("DELETE FROM history_v2 WHERE digest=?1",[&digest]).map_err(|e|e.to_string())?;
    db.execute("INSERT INTO history_v2(digest,payload,preview,kind,copied_at) VALUES(?1,?2,?3,?4,?5)",params![digest,bytes,preview,kind,at]).map_err(|e|e.to_string())?;
    Ok(())
}
impl History{
    pub fn init(&self,dir:PathBuf)->Result<(),String>{std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;*self.inner.lock().map_err(|_|"History unavailable")?=Some(dir.join("clipboard.sqlite3"));Ok(())}
    pub fn start_maintenance(&self){
        let h=self.clone();
        std::thread::spawn(move||loop{
            if let Err(e)=h.purge_existing(){eprintln!("Clipboard history maintenance: {e}");}
            std::thread::sleep(std::time::Duration::from_secs(3600));
        });
    }
    fn purge_existing(&self)->Result<(),String>{
        let guard=self.inner.lock().map_err(|_|"History unavailable")?;
        if let Some(path)=guard.as_ref(){if path.exists(){let _db=connect(path)?;self.changed();}}
        Ok(())
    }
    pub fn revision(&self)->u64{self.revision.load(Ordering::Acquire)}
    fn changed(&self){self.revision.fetch_add(1,Ordering::AcqRel);}
    pub fn enabled(&self)->bool{self.enabled.load(Ordering::Acquire)}
    pub fn set_enabled(&self,enabled:bool)->Result<(),String>{let _guard=self.inner.lock().map_err(|_|"History unavailable")?;if self.enabled.swap(enabled,Ordering::AcqRel)!=enabled{self.generation.fetch_add(1,Ordering::AcqRel);self.changed();}Ok(())}
    fn with_db<T>(&self,op:impl FnOnce(&mut Connection)->Result<T,String>)->Result<T,String>{let guard=self.inner.lock().map_err(|_|"History unavailable")?;let mut db=connect(guard.as_ref().ok_or("History unavailable")?)?;op(&mut db)}
    pub fn cancel_pending(&self){self.generation.fetch_add(1,Ordering::AcqRel);}
    pub fn generation(&self)->u64{self.generation.load(Ordering::Acquire)}
    pub fn record_bundle(&self,bundle:&Bundle)->Result<(),String>{self.record_generation(bundle,self.generation())}
    pub fn record_generation(&self,bundle:&Bundle,generation:u64)->Result<(),String>{
        if !self.enabled()||self.generation()!=generation{return Ok(());}
        self.with_db(|db|{
            if !self.enabled()||self.generation()!=generation{return Ok(());}
            let tx=db.transaction().map_err(|e|e.to_string())?;
            insert(&tx,bundle,now())?;
            tx.execute("DELETE FROM history_v2 WHERE id NOT IN (SELECT id FROM history_v2 ORDER BY copied_at DESC,id DESC LIMIT ?1)",[MAX_ITEMS]).map_err(|e|e.to_string())?;
            // Keep the newest contiguous set whose combined payload fits the budget.
            tx.execute("DELETE FROM history_v2 WHERE id IN (SELECT id FROM (SELECT id,SUM(length(payload)) OVER (ORDER BY copied_at DESC,id DESC) AS total FROM history_v2) WHERE total>?1)",[MAX_DB_BYTES]).map_err(|e|e.to_string())?;
            if !self.enabled()||self.generation()!=generation{return Ok(());}
            tx.commit().map_err(|e|e.to_string())?;self.changed();Ok(())
        })
    }
    pub fn entries(&self)->Result<Vec<Entry>,String>{self.with_db(|db|{
        let mut stmt=db.prepare("SELECT id,preview,kind,copied_at FROM history_v2 ORDER BY copied_at DESC,id DESC").map_err(|e|e.to_string())?;
        let rows=stmt.query_map([],|r|Ok(Entry{id:r.get(0)?,preview:r.get(1)?,kind:r.get(2)?,copied_at:r.get(3)?})).map_err(|e|e.to_string())?;
        rows.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())
    })}
    pub fn get(&self,id:i64)->Result<Bundle,String>{self.with_db(|db|{let bytes:Vec<u8>=db.query_row("SELECT payload FROM history_v2 WHERE id=?1 AND length(payload)<=?2",params![id,MAX_PAYLOAD+4096],|r|r.get(0)).map_err(|e|e.to_string())?;let b:Bundle=codec().deserialize(&bytes).map_err(|e|e.to_string())?;b.validate()?;Ok(b)})}
    pub fn remove(&self,id:i64)->Result<(),String>{self.with_db(|db|{db.execute("DELETE FROM history_v2 WHERE id=?1",[id]).map_err(|e|e.to_string())?;self.changed();Ok(())})}
    pub fn clear(&self)->Result<(),String>{self.with_db(|db|{self.generation.fetch_add(1,Ordering::AcqRel);db.execute("DELETE FROM history_v2",[]).map_err(|e|e.to_string())?;self.changed();Ok(())})}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn history_opt_in_and_dedup(){
        let d=tempfile::tempdir().unwrap();let h=History::default();h.init(d.path().into()).unwrap();
        h.record_bundle(&Bundle::text("secret")).unwrap();assert!(h.entries().unwrap().is_empty());h.set_enabled(true).unwrap();
        for i in 0..105{h.record_bundle(&Bundle::text(&format!("value {i}"))).unwrap();}
        h.record_bundle(&Bundle::text("value 103")).unwrap();let rows=h.entries().unwrap();assert_eq!(rows.len(),100);assert_eq!(rows[0].preview,"value 103");
        assert_eq!(h.get(rows[0].id).unwrap().plain_text().as_deref(),Some("value 103"));h.remove(rows[0].id).unwrap();assert_eq!(h.entries().unwrap().len(),99);
        h.set_enabled(false).unwrap();h.record_bundle(&Bundle::text("secret")).unwrap();assert_eq!(h.entries().unwrap().len(),99);let generation=h.generation();h.clear().unwrap();h.set_enabled(true).unwrap();h.record_generation(&Bundle::text("stale"),generation).unwrap();assert!(h.entries().unwrap().is_empty());
    }
}

#[cfg(test)]
mod retention_tests{
    use super::*;
    #[test]fn migrate_legacy_and_expire(){
        let d=tempfile::tempdir().unwrap();
        let db=Connection::open(d.path().join("clipboard.sqlite3")).unwrap();
        db.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL UNIQUE,copied_at INTEGER NOT NULL);").unwrap();
        db.execute("INSERT INTO history(text,copied_at) VALUES(?1,?2)",params!["fresh",now()]).unwrap();
        db.execute("INSERT INTO history(text,copied_at) VALUES(?1,?2)",params!["expired",now()-TTL-1]).unwrap();
        drop(db);
        let h=History::default();h.init(d.path().into()).unwrap();
        let rows=h.entries().unwrap();assert_eq!(rows.len(),1);assert_eq!(rows[0].preview,"fresh");
        assert_eq!(h.get(rows[0].id).unwrap().plain_text().as_deref(),Some("fresh"));
        assert_eq!(h.entries().unwrap().len(),1);
    }
    #[test]fn rich_format_roundtrip(){
        use crate::clipboard_formats::{Format,Part};
        let d=tempfile::tempdir().unwrap();let h=History::default();h.init(d.path().into()).unwrap();h.set_enabled(true).unwrap();
        let mut bundle=Bundle::text("bold");
        bundle.parts.push(Part{format:Format::Html,bytes:b"<b>bold</b>".to_vec()});
        h.record_bundle(&bundle).unwrap();
        let row=h.entries().unwrap().remove(0);assert_eq!(row.kind,"rich text");assert_eq!(h.get(row.id).unwrap(),bundle);
    }
}
