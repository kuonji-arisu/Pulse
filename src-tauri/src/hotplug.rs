//! Windows only wakes discovery on HID interface arrival/removal.
//! The callback never touches HID, Tauri, or blocking queues.
use crate::monitor::Event;
use std::{ffi::c_void, sync::mpsc::SyncSender};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;

pub struct Watch {
    handle: HCMNOTIFICATION,
    sender: Option<Box<SyncSender<Event>>>,
}

unsafe extern "system" fn notify(
    _: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    size: u32,
) -> u32 {
    // SAFETY: registration holds the boxed sender until unregister has completed.
    let tx = unsafe { &*context.cast::<SyncSender<Event>>() };
    // Preserve removals even if a new device takes the same path inside the debounce window.
    let mut event = Event::Topology;
    if action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL && !data.is_null() {
        let at = std::time::Instant::now();
        let offset = std::mem::offset_of!(CM_NOTIFY_EVENT_DATA, u.DeviceInterface.SymbolicLink);
        if size as usize > offset {
            // SAFETY: this watch only registers DeviceInterface. The callback size includes
            // its variable-length UTF-16 tail, copied before the callback returns.
            let units = unsafe {
                std::slice::from_raw_parts(
                    data.cast::<u8>().add(offset).cast::<u16>(),
                    (size as usize - offset) / 2,
                )
            };
            let end = units.iter().position(|v| *v == 0).unwrap_or(units.len());
            if let Ok(path) = String::from_utf16(&units[..end]) {
                event = Event::Removed(path, at)
            }
        }
    }
    let _ = tx.try_send(event);
    0
}

impl Watch {
    pub fn start(tx: SyncSender<Event>) -> Option<Self> {
        let filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                    // GUID_DEVINTERFACE_HID
                    ClassGuid: windows_sys::core::GUID::from_u128(
                        0x4d1e55b2_f16f_11cf_88cb_001111000030,
                    ),
                },
            },
            ..Default::default()
        };
        let sender = Box::new(tx);
        let mut handle = std::ptr::null_mut();
        let result = unsafe {
            CM_Register_Notification(
                &filter,
                std::ptr::from_ref(&*sender).cast(),
                Some(notify),
                &mut handle,
            )
        };
        if result == CR_SUCCESS {
            Some(Self {
                handle,
                sender: Some(sender),
            })
        } else {
            None
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        // CM_Unregister_Notification waits for in-flight callbacks. Keep context
        // alive on unregister failure rather than risk a dangling pointer.
        if unsafe { CM_Unregister_Notification(self.handle) } != CR_SUCCESS {
            std::mem::forget(self.sender.take());
        }
    }
}

#[test]
fn hid_watch_can_register_and_unregister() {
    let (tx, _rx) = std::sync::mpsc::sync_channel(1);
    let watch = Watch::start(tx).expect("HID notifications unavailable");
    drop(watch);
}
