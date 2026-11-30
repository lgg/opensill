use opensill_core::settings::Settings;
use std::{io::Write,path::PathBuf,sync::Mutex};
#[derive(Default)]
pub struct Preferences(Mutex<(Option<PathBuf>,Settings)>);
impl Preferences {
    pub fn init(&self, dir:PathBuf)->Result<(),String>{
        std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
        let path=dir.join("settings.json");
        let mut state=self.0.lock().map_err(|_|"Settings unavailable")?;
        state.0=Some(path.clone());
        if path.exists() {
            let bytes=std::fs::read(&path).map_err(|e|e.to_string())?;
            if bytes.len()>256*1024 {return Err("Settings file too large".into());}
            let value:Settings=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
            value.validate()?;state.1=value;
        }
        Ok(())
    }
    pub fn get(&self)->Settings{self.0.lock().unwrap_or_else(|e|e.into_inner()).1.clone()}
    pub fn update(&self,edit:impl FnOnce(&mut Settings))->Result<(),String>{
        let mut state=self.0.lock().map_err(|_|"Settings unavailable")?;
        let mut value=state.1.clone();edit(&mut value);value.validate()?;
        Self::write(&mut state,value)
    }
    pub fn save(&self,value:Settings)->Result<(),String>{
        value.validate()?;
        let mut state=self.0.lock().map_err(|_|"Settings unavailable")?;
        Self::write(&mut state,value)
    }
    fn write(state:&mut (Option<PathBuf>,Settings),value:Settings)->Result<(),String>{
        let path=state.0.as_ref().ok_or("No settings directory")?;
        let dir=path.parent().ok_or("No settings parent")?;
        let mut tmp=tempfile::NamedTempFile::new_in(dir).map_err(|e|e.to_string())?;
        let bytes=serde_json::to_vec_pretty(&value).map_err(|e|e.to_string())?;
        if bytes.len()>256*1024{return Err("Settings exceed 256 KB; remove unused extensions".into());}
        tmp.write_all(&bytes).and_then(|_|tmp.as_file().sync_all()).map_err(|e|e.to_string())?;
        tmp.persist(path).map_err(|e|e.to_string())?;
        state.1=value;Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn settings_round_trip(){
        let d=tempfile::tempdir().unwrap();let p=Preferences::default();p.init(d.path().into()).unwrap();
        let mut s=p.get();s.translation_language="de".into();p.save(s.clone()).unwrap();
        let q=Preferences::default();q.init(d.path().into()).unwrap();assert_eq!(q.get(),s);
    }
}
