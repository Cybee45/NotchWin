use crate::events::{AppEvent, EventBus, NotificationKind};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{implement, Result, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationEventHandler,
    IUIAutomationEventHandler_Impl, TreeScope_Subtree, UIA_ControlTypePropertyId,
    UIA_TextControlTypeId, UIA_Window_WindowOpenedEventId, UIA_EVENT_ID,
};

#[implement(IUIAutomationEventHandler)]
struct ToastUiaHandler {
    automation: IUIAutomation,
    bus: EventBus,
    last_dedup: Mutex<(String, Instant)>,
}

impl IUIAutomationEventHandler_Impl for ToastUiaHandler_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: Option<&IUIAutomationElement>,
        eventid: UIA_EVENT_ID,
    ) -> Result<()> {
        if eventid != UIA_Window_WindowOpenedEventId {
            return Ok(());
        }
        let Some(el) = sender else {
            return Ok(());
        };

        unsafe {
            let class_name = el
                .CurrentClassName()
                .map(|b| b.to_string())
                .unwrap_or_default();
            let win_name = el
                .CurrentName()
                .map(|b| b.to_string())
                .unwrap_or_default();

            let lower_name = win_name.to_ascii_lowercase();
            let is_toast_window = class_name == "Windows.UI.Core.CoreWindow"
                && (lower_name.contains("notification") || lower_name.contains("pemberitahuan"));

            if !is_toast_window {
                return Ok(());
            }

            // Collect visible text nodes inside the Windows 11 toast popup.
            let cond = self.automation.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_TextControlTypeId.0 as i32),
            )?;
            let found = el.FindAll(TreeScope_Subtree, &cond)?;
            let count = found.Length().unwrap_or(0).min(12);

            let mut lines: Vec<String> = Vec::new();
            for i in 0..count {
                if let Ok(node) = found.GetElement(i) {
                    if let Ok(name) = node.CurrentName() {
                        let s = name.to_string();
                        let trimmed = s.trim();
                        if !trimmed.is_empty()
                            && !lines.iter().any(|existing| existing == trimmed)
                        {
                            lines.push(trimmed.to_string());
                        }
                    }
                }
            }

            if lines.is_empty() {
                return Ok(());
            }

            let (app_name, title, body) = match lines.len() {
                1 => ("Windows".to_string(), lines[0].clone(), String::new()),
                2 => ("Windows".to_string(), lines[0].clone(), lines[1].clone()),
                _ => (lines[0].clone(), lines[1].clone(), lines[2..].join(" ")),
            };

            let dedup_key = format!("{}|{}|{}", app_name, title, body);
            if let Ok(mut guard) = self.last_dedup.lock() {
                if guard.0 == dedup_key && guard.1.elapsed() < Duration::from_secs(2) {
                    return Ok(());
                }
                *guard = (dedup_key, Instant::now());
            }

            self.bus.send(AppEvent::NotificationReceived {
                kind: NotificationKind::AppToast,
                app_name,
                title,
                body,
            });
        }
        Ok(())
    }
}

/// Official UI Automation listener for real Windows 11 toast notifications.
/// Works in unpackaged Win32 `.exe` binaries without admin privileges or MSIX certs.
pub fn spawn_notification_listener(bus: EventBus) {
    thread::Builder::new()
        .name("notchwin-uia-notif".into())
        .spawn(move || run_uia_thread(bus))
        .expect("spawn notification listener");
}

fn run_uia_thread(bus: EventBus) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let automation: IUIAutomation = match CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) {
            Ok(a) => a,
            Err(_) => {
                CoUninitialize();
                return;
            }
        };

        let root = match automation.GetRootElement() {
            Ok(r) => r,
            Err(_) => {
                CoUninitialize();
                return;
            }
        };

        let handler: IUIAutomationEventHandler = ToastUiaHandler {
            automation: automation.clone(),
            bus,
            last_dedup: Mutex::new((String::new(), Instant::now() - Duration::from_secs(10))),
        }
        .into();

        if automation
            .AddAutomationEventHandler(
                UIA_Window_WindowOpenedEventId,
                &root,
                TreeScope_Subtree,
                None,
                &handler,
            )
            .is_ok()
        {
            // Keep COM MTA apartment alive cleanly at 0% CPU.
            loop {
                thread::sleep(Duration::from_secs(60));
            }
        }

        CoUninitialize();
    }
}
