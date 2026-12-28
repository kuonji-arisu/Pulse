#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod adapters;
mod alerts;
mod core;
mod hotplug;
mod monitor;
mod panel;
mod protocols;
mod session;
mod settings;
use crate::core::Device;
use monitor::{Discovery, Event};
use std::sync::{
    mpsc::{self, SyncSender},
    Arc, Mutex,
};
use tauri::{Emitter, Manager};
#[derive(serde::Serialize, Clone)]
struct LiveState<'a> {
    id: &'a core::identity::DeviceId,
    samples: &'a core::state::Samples,
    connection: core::state::Connection,
    link: &'static str,
}
#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    devices: Vec<Device>,
    discovery: Discovery,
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
async fn refresh(state: tauri::State<'_, State>) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    state
        .tx
        .try_send(Event::Refresh(tx))
        .map_err(|err| match err {
            mpsc::TrySendError::Full(_) => "busy",
            mpsc::TrySendError::Disconnected(_) => "unavailable",
        })?;
    match tokio::time::timeout(std::time::Duration::from_secs(8), rx).await {
        Ok(Ok(true)) => Ok(()),
        Ok(Ok(false)) => Err("scan".into()),
        Ok(Err(_)) => Err("unavailable".into()),
        Err(_) => Err("timeout".into()),
    }
}
fn publish(
    a: &tauri::AppHandle,
    alerts: &mut alerts::Alerts,
    devices: Vec<Device>,
    commit: Option<core::Commit>,
    discovery: Discovery,
) -> Option<std::time::Instant> {
    let state = a.state::<State>();
    let prefs = a.state::<settings::Settings>();
    let retry = alerts.update(&devices, prefs.get());
    let failed_alerts = devices
        .iter()
        .filter(|d| alerts.failed(&d.id))
        .map(|d| d.id.clone())
        .collect();
    let next = Arc::new(Snapshot {
        devices,
        discovery,
        failed_alerts,
    });
    let mut cache = state.snapshot.lock().unwrap();
    let full = commit.is_none()
        || cache.failed_alerts != next.failed_alerts
        || cache.discovery != discovery
        || cache.devices.len() != next.devices.len()
        || cache
            .devices
            .iter()
            .zip(&next.devices)
            .any(|(a, b)| a.id != b.id || a.profile != b.profile);
    *cache = next.clone();
    if !full && !commit.is_some_and(|event| event.publish) {
        return retry;
    }
    drop(cache);
    if a.get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false))
    {
        let result = if full {
            a.emit("devices", next.as_ref())
        } else {
            let readings: Vec<_> = next
                .devices
                .iter()
                .map(|d| LiveState {
                    id: &d.id,
                    samples: &d.samples,
                    connection: d.connection,
                    link: d.link,
                })
                .collect();
            a.emit("readings", &readings)
        };
        if let Err(error) = result {
            eprintln!("Panel update failed: {error}");
        }
    }
    retry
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
            refresh,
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
                let mut alerts = alerts::Alerts::default();
                monitor::run(tx, rx, |devices, commit, discovery| {
                    publish(&a, &mut alerts, devices, commit, discovery)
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
