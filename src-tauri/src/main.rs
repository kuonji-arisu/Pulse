#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acquisition;
mod adapters;
mod alerts;
mod command;
mod core;
mod event;
mod features;
mod hotplug;
mod ipc;
mod monitor;
mod panel;
mod protocols;
mod reports;
mod session;
mod settings;
use crate::core::Device;
use monitor::{Discovery, Event};
use std::sync::{
    mpsc::{self, SyncSender},
    Arc, Mutex,
};
use tauri::{Emitter, Manager};
#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    version: u64,
    devices: Vec<Device>,
    discovery: Discovery,
    write_warning: Option<u64>,
    failed_alerts: Vec<core::identity::DeviceId>,
}

struct State {
    snapshot: Mutex<Arc<Snapshot>>,
    tx: SyncSender<Event>,
}
#[tauri::command]
fn snapshot(state: tauri::State<State>) -> Snapshot {
    state.snapshot.lock().unwrap().as_ref().clone()
}
#[tauri::command]
fn acknowledge_write(state: tauri::State<State>, id: u64) -> Result<(), &'static str> {
    state
        .tx
        .try_send(Event::Acknowledge(id))
        .map_err(|_| "busy")
}
#[tauri::command]
async fn refresh(state: tauri::State<'_, State>) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    state
        .tx
        .try_send(Event::Refresh(tx))
        .map_err(|err| match err {
            mpsc::TrySendError::Full(_) => "busy",
            mpsc::TrySendError::Disconnected(_) => "serviceUnavailable",
        })?;
    match tokio::time::timeout(std::time::Duration::from_secs(8), rx).await {
        Ok(Ok(true)) => Ok(()),
        Ok(Ok(false)) => Err("scan".into()),
        Ok(Err(_)) => Err("serviceUnavailable".into()),
        Err(_) => Err("timeout".into()),
    }
}
#[derive(Default)]
struct Publisher {
    alerts: alerts::Alerts,
    next_heartbeat: Option<std::time::Instant>,
}
impl Publisher {
    fn schedule(&mut self, now: std::time::Instant, changed: bool) -> Option<std::time::Instant> {
        if !changed {
            if let Some(at) = self.next_heartbeat.filter(|at| *at > now) {
                return Some(at);
            }
        }
        self.next_heartbeat = Some(now + std::time::Duration::from_secs(30));
        None
    }
    fn publish(
        &mut self,
        a: &tauri::AppHandle,
        devices: Vec<Device>,
        commit: Option<core::Commit>,
        discovery: Discovery,
        write_warning: Option<u64>,
    ) -> Option<std::time::Instant> {
        let state = a.state::<State>();
        let prefs = a.state::<settings::Settings>();
        let retry = self.alerts.update(&devices, prefs.get());
        let failed_alerts = devices
            .iter()
            .filter(|d| self.alerts.failed(&d.id))
            .map(|d| d.id.clone())
            .collect();
        let mut cache = state.snapshot.lock().unwrap();
        let immediate = commit.as_ref().is_none_or(core::Commit::requires_snapshot)
            || cache.write_warning != write_warning
            || cache.failed_alerts != failed_alerts
            || cache.discovery != discovery;
        let next = Arc::new(Snapshot {
            version: cache.version + 1,
            devices,
            discovery,
            failed_alerts,
            write_warning,
        });
        *cache = next.clone();
        drop(cache);
        if let Some(at) = self.schedule(std::time::Instant::now(), immediate) {
            return Some(retry.map_or(at, |t| t.min(at)));
        }
        if a.get_webview_window("main")
            .is_some_and(|w| w.is_visible().unwrap_or(false))
        {
            if let Err(error) = a.emit("devices", next.as_ref()) {
                eprintln!("Panel update failed: {error}");
            }
        }
        retry
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = panel::show(app);
        }))
        .on_page_load(|view, _| {
            #[cfg(windows)]
            if let Ok(hwnd) = view.window().hwnd() {
                panel::hide_native_scrollbars(hwnd.0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            acknowledge_write,
            refresh,
            ipc::device_command,
            settings::preferences,
            panel::hide
        ])
        .setup(|app| {
            let (tx, rx) = mpsc::sync_channel(32);
            app.manage(State {
                snapshot: Mutex::default(),
                tx: tx.clone(),
            });
            app.manage(settings::Settings::load(
                app.path().app_config_dir()?.join("notifications.json"),
            ));
            panel::setup(app)?;
            let a = app.handle().clone();
            std::thread::spawn(move || {
                let mut publisher = Publisher::default();
                monitor::run(tx, rx, |devices, commit, discovery, warning| {
                    publisher.publish(&a, devices, commit, discovery, warning)
                })
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Pulse startup failed")
        .run(|_, event| {
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit()
            }
        });
}
#[cfg(test)]
mod acceptance;
