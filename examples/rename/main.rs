// Example only. In an app, call the same migration function used at startup.
use anyhow::Result;
use std::{env, fs, path::PathBuf};
fn main() -> Result<()> {
    let path = |key: &str| PathBuf::from(env::var_os(key).expect("run through aftershift"));
    let config = path("AFTERSHIFT_NEW_CONFIG");
    let data = path("AFTERSHIFT_NEW_DATA");
    fs::create_dir_all(&config)?;
    fs::create_dir_all(&data)?;
    let settings = config.join("settings.json");
    if !settings.try_exists()? {
        let bytes = fs::read(path("AFTERSHIFT_OLD_CONFIG").join("prefs.json"))?;
        let mut doc: serde_json::Value = serde_json::from_slice(&bytes)?;
        doc["schema"] = 2.into();
        fs::write(settings, serde_json::to_vec(&doc)?)?;
    }
    if env::var("AFTERSHIFT_INTERRUPT").as_deref() == Ok("settings") {
        fs::write(path("AFTERSHIFT_READY"), "settings")?;
        loop {
            std::thread::park();
        }
    }
    let notes = data.join("notes.txt");
    if !notes.try_exists()? {
        fs::copy(path("AFTERSHIFT_OLD_DATA").join("notes.txt"), notes)?;
    }
    Ok(())
}
