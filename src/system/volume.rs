use crate::events::{AppEvent, EventBus};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;
use windows::core::{implement, GUID, PCWSTR, Result};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

/// PKEY_Device_FriendlyName = {a45c254e-df1c-4efd-8020-67d146a850e0}, 14
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[derive(Debug, Clone, Copy)]
pub enum VolumeCommand {
    ToggleMute,
    SetLevel(f32),
    RebindDefaultDevice,
}

#[derive(Clone)]
pub struct VolumeHandle {
    tx: Sender<VolumeCommand>,
}

impl VolumeHandle {
    pub fn toggle_mute(&self) {
        let _ = self.tx.send(VolumeCommand::ToggleMute);
    }

    pub fn set_level(&self, level: f32) {
        let _ = self.tx.send(VolumeCommand::SetLevel(level.clamp(0.0, 1.0)));
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    bus: EventBus,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if let Some(data) = unsafe { pnotify.as_ref() } {
            self.bus.send(AppEvent::VolumeChanged {
                level: data.fMasterVolume.clamp(0.0, 1.0),
                muted: data.bMuted.as_bool(),
                show_hud: true,
            });
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotifyClient {
    bus: EventBus,
    cmd_tx: Sender<VolumeCommand>,
}

impl IMMNotificationClient_Impl for DeviceNotifyClient_Impl {
    fn OnDeviceStateChanged(&self, _pwstrdeviceid: &PCWSTR, _dwnewstate: DEVICE_STATE) -> Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.cmd_tx.send(VolumeCommand::RebindDefaultDevice);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _pwstrdeviceid: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

fn friendly_name(device: &IMMDevice) -> String {
    unsafe {
        if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
            if let Ok(prop) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) {
                let text = prop.to_string();
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    "Audio Output".to_string()
}

pub fn spawn_volume_service(bus: EventBus) -> VolumeHandle {
    let (tx, rx) = mpsc::channel();
    let tx_clone = tx.clone();

    thread::Builder::new()
        .name("notchwin-volume".into())
        .spawn(move || run_volume_thread(bus, tx_clone, rx))
        .expect("spawn volume thread");

    VolumeHandle { tx }
}

fn bind_endpoint(
    enumerator: &IMMDeviceEnumerator,
    callback: &IAudioEndpointVolumeCallback,
) -> Option<(IAudioEndpointVolume, String, f32, bool)> {
    unsafe {
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let name = friendly_name(&device);
        let ep: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let _ = ep.RegisterControlChangeNotify(callback);
        let level = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        Some((ep, name, level, muted))
    }
}

fn run_volume_thread(bus: EventBus, cmd_tx: Sender<VolumeCommand>, rx: Receiver<VolumeCommand>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let enumerator: IMMDeviceEnumerator = match unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    } {
        Ok(e) => e,
        Err(_) => {
            unsafe { CoUninitialize() };
            return;
        }
    };

    let vol_cb: IAudioEndpointVolumeCallback = VolumeCallback { bus: bus.clone() }.into();
    let dev_cb: IMMNotificationClient = DeviceNotifyClient {
        bus: bus.clone(),
        cmd_tx,
    }
    .into();

    unsafe {
        let _ = enumerator.RegisterEndpointNotificationCallback(&dev_cb);
    }

    let mut current: Option<(IAudioEndpointVolume, String)> = None;
    if let Some((ep, name, level, muted)) = bind_endpoint(&enumerator, &vol_cb) {
        bus.send(AppEvent::VolumeChanged {
            level,
            muted,
            show_hud: false,
        });
        current = Some((ep, name));
    }

    while let Ok(cmd) = rx.recv() {
        match cmd {
            VolumeCommand::ToggleMute => {
                if let Some((ref ep, _)) = current {
                    unsafe {
                        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        let _ = ep.SetMute(!muted, std::ptr::null());
                    }
                }
            }
            VolumeCommand::SetLevel(lvl) => {
                if let Some((ref ep, _)) = current {
                    unsafe {
                        let _ = ep.SetMute(false, std::ptr::null());
                        let _ = ep.SetMasterVolumeLevelScalar(lvl, std::ptr::null());
                    }
                }
            }
            VolumeCommand::RebindDefaultDevice => {
                // Brief settle so Windows finishes switching audio endpoint.
                thread::sleep(Duration::from_millis(120));
                let prev_name = current.as_ref().map(|(_, n)| n.clone());
                if let Some((old_ep, _)) = current.take() {
                    unsafe {
                        let _ = old_ep.UnregisterControlChangeNotify(&vol_cb);
                    }
                }
                if let Some((ep, name, level, muted)) = bind_endpoint(&enumerator, &vol_cb) {
                    bus.send(AppEvent::VolumeChanged {
                        level,
                        muted,
                        show_hud: false,
                    });
                    if prev_name.as_deref() != Some(name.as_str()) {
                        bus.send(AppEvent::AudioDeviceChanged {
                            device_name: name.clone(),
                            connected: true,
                        });
                    }
                    current = Some((ep, name));
                }
            }
        }
    }

    if let Some((old_ep, _)) = current.take() {
        unsafe {
            let _ = old_ep.UnregisterControlChangeNotify(&vol_cb);
        }
    }
    unsafe {
        let _ = enumerator.UnregisterEndpointNotificationCallback(&dev_cb);
        CoUninitialize();
    }
}
