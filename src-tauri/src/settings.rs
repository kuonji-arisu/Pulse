use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, sync::Mutex};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Preferences {
    pub enabled: bool,
    pub threshold: u8,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 15,
        }
    }
}
impl Preferences {
    fn valid(&self) -> bool {
        (1..=99).contains(&self.threshold)
    }
}

pub struct Settings {
    path: PathBuf,
    current: Mutex<Option<Preferences>>,
}
impl Settings {
    pub fn load(path: PathBuf) -> Self {
        let prefs = Self::read(&path);
        Self {
            path,
            current: Mutex::new(prefs),
        }
    }
    fn read(path: &std::path::Path) -> Option<Preferences> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice::<Preferences>(&bytes)
                .ok()
                .map(|mut p| {
                    // Earlier versions allowed a threshold that could never rearm.
                    if p.threshold == 100 {
                        p.threshold = 99;
                    }
                    p
                })
                .filter(Preferences::valid),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Preferences::default()),
            Err(_) => None,
        }
    }
    fn read_or_retry(&self) -> Result<Preferences, String> {
        let mut current = self.current.lock().unwrap();
        if current.is_none() {
            *current = Self::read(&self.path);
        }
        current.ok_or_else(|| "preferencesRead".into())
    }
    pub fn get(&self) -> Preferences {
        self.current.lock().unwrap().unwrap_or(Preferences {
            enabled: false,
            ..Preferences::default()
        })
    }
    fn save(&self, next: Preferences) -> Result<(), String> {
        if !next.valid() {
            return Err("threshold".into());
        }
        let mut current = self.current.lock().unwrap();
        let temp = self.path.with_extension("tmp");
        let bytes = serde_json::to_vec(&next).map_err(|_| "preferencesSave")?;
        fs::create_dir_all(self.path.parent().unwrap())
            .and_then(|_| fs::write(&temp, bytes))
            .and_then(|_| fs::rename(temp, &self.path))
            .map_err(|e| {
                eprintln!("Saving preferences failed: {e}");
                "preferencesSave"
            })?;
        *current = Some(next);
        Ok(())
    }
}
#[tauri::command]
pub async fn preferences(
    state: tauri::State<'_, Settings>,
    monitor: tauri::State<'_, crate::State>,
    next: Option<Preferences>,
) -> Result<Preferences, String> {
    let previous = state.get();
    if let Some(prefs) = next {
        state.save(prefs)?;
    }
    let current = state.read_or_retry()?;
    if previous != current {
        let tx = monitor.tx.clone();
        // Never block the window thread on a full coordinator queue.
        tauri::async_runtime::spawn_blocking(move || {
            if tx.send(crate::monitor::Event::PreferencesChanged).is_err() {
                eprintln!("Monitor unavailable after preference change");
            }
        });
    }
    Ok(current)
}
#[test]
fn persists_only_valid_preferences() {
    let path = std::env::temp_dir().join(format!("pulse-settings-{}.json", std::process::id()));
    let settings = Settings::load(path.clone());
    let prefs = Preferences {
        enabled: false,
        threshold: 22,
    };
    settings.save(Preferences::default()).unwrap();
    settings.save(prefs).unwrap();
    for threshold in [0, 100, 101] {
        assert!(settings.save(Preferences { threshold, ..prefs }).is_err());
    }
    assert_eq!(settings.get(), prefs);
    assert_eq!(Settings::load(path.clone()).get(), prefs);
    fs::remove_file(path).unwrap();
}

#[test]
fn unreadable_preferences_never_enable_alerts_and_can_recover() {
    let path = std::env::temp_dir().join(format!("pulse-invalid-{}.json", std::process::id()));
    fs::write(&path, b"invalid").unwrap();
    let settings = Settings::load(path.clone());
    assert!(settings.read_or_retry().is_err());
    assert!(!settings.get().enabled);
    assert_eq!(fs::read(&path).unwrap(), b"invalid");
    fs::write(&path, serde_json::to_vec(&Preferences::default()).unwrap()).unwrap();
    assert_eq!(settings.read_or_retry().unwrap(), Preferences::default());
    fs::remove_file(path).unwrap();
}

#[test]
fn legacy_max_threshold_is_read_as_99_without_overwriting_the_file() {
    let path = std::env::temp_dir().join(format!("pulse-legacy-{}.json", std::process::id()));
    let raw = br#"{"threshold":100,"enabled":false}"#;
    fs::write(&path, raw).unwrap();
    let settings = Settings::load(path.clone());
    assert_eq!(
        settings.get(),
        Preferences {
            enabled: false,
            threshold: 99
        }
    );
    assert_eq!(fs::read(&path).unwrap(), raw);
    fs::remove_file(path).unwrap();
}
