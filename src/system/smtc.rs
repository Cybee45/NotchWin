use crate::events::{AppEvent, EventBus, MediaCommand, MediaSnapshot, MediaStatus};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

#[derive(Clone)]
pub struct MediaHandle {
    tx: Sender<MediaCommand>,
}

impl MediaHandle {
    pub fn send(&self, cmd: MediaCommand) {
        let _ = self.tx.send(cmd);
    }
}

pub fn spawn_media_service(bus: EventBus) -> MediaHandle {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("notchwin-smtc".into())
        .spawn(move || run_media_thread(bus, rx))
        .expect("spawn media thread");
    MediaHandle { tx }
}

fn friendly_app_name(raw_id: &str) -> String {
    let clean = raw_id.trim();
    if clean.is_empty() {
        return "Media".to_string();
    }
    let lower = clean.to_ascii_lowercase();
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome".to_string();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".to_string();
    }
    if lower.contains("firefox") {
        return "Firefox".to_string();
    }
    if lower.contains("brave") {
        return "Brave".to_string();
    }
    if lower.contains("applemusic") || lower.contains("itunes") {
        return "Apple Music".to_string();
    }
    if lower.contains("vlc") {
        return "VLC".to_string();
    }
    if lower.contains("foobar") {
        return "foobar2000".to_string();
    }
    if lower.contains("zune") || lower.contains("media.player") {
        return "Media Player".to_string();
    }
    let base = clean
        .rsplit(|c| c == '\\' || c == '!' || c == '.')
        .find(|seg| !seg.is_empty() && !seg.eq_ignore_ascii_case("exe") && !seg.eq_ignore_ascii_case("app"))
        .unwrap_or(clean);
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Media".to_string(),
    }
}

fn read_thumbnail_bytes(thumb_ref: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let len = size as u32;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(len).ok()?.get().ok()?;
    if loaded == 0 {
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

fn read_session_snapshot(
    session: &GlobalSystemMediaTransportControlsSession,
    last_track_key: &mut String,
    last_art: &mut Option<Vec<u8>>,
    art_rev: &mut u64,
) -> MediaSnapshot {
    let app_name = session
        .SourceAppUserModelId()
        .map(|s| friendly_app_name(&s.to_string_lossy()))
        .unwrap_or_else(|_| "Media".to_string());

    let playback_status = session
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .map(|s| match s {
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => MediaStatus::Playing,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => MediaStatus::Paused,
            _ => MediaStatus::Empty,
        })
        .unwrap_or(MediaStatus::Empty);

    let (position_secs, duration_secs) = session
        .GetTimelineProperties()
        .map(|t| {
            let start = t.StartTime().map(|d| d.Duration).unwrap_or(0);
            let end = t.EndTime().map(|d| d.Duration).unwrap_or(0);
            let pos = t.Position().map(|d| d.Duration).unwrap_or(0);
            let dur = ((end - start).max(0) as f64) / 10_000_000.0;
            let cur = ((pos - start).max(0) as f64) / 10_000_000.0;
            (cur.min(dur.max(cur)), dur)
        })
        .unwrap_or((0.0, 0.0));

    let props = match session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.get())
    {
        Ok(p) => p,
        Err(_) => {
            return MediaSnapshot {
                status: MediaStatus::Empty,
                updated_at: Instant::now(),
                ..Default::default()
            };
        }
    };

    let title = props
        .Title()
        .map(|s| s.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    let artist = props
        .Artist()
        .map(|s| s.to_string_lossy().trim().to_string())
        .unwrap_or_default();

    if title.is_empty() {
        return MediaSnapshot {
            status: MediaStatus::Empty,
            updated_at: Instant::now(),
            ..Default::default()
        };
    }

    let track_key = format!("{}|{}|{}", app_name, title, artist);
    if *last_track_key != track_key {
        *last_track_key = track_key;
        let fetched = props.Thumbnail().ok().and_then(|r| read_thumbnail_bytes(&r));
        *last_art = fetched;
        *art_rev = art_rev.wrapping_add(1);
    }

    let status = if playback_status == MediaStatus::Empty {
        MediaStatus::Paused
    } else {
        playback_status
    };

    MediaSnapshot {
        status,
        title,
        artist,
        app_name,
        position_secs,
        duration_secs,
        updated_at: Instant::now(),
        artwork_bytes: last_art.clone(),
        artwork_revision: *art_rev,
    }
}

fn run_media_thread(bus: EventBus, rx: Receiver<MediaCommand>) {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut last_track_key = String::new();
    let mut last_art: Option<Vec<u8>> = None;
    let mut art_rev: u64 = 0;
    let mut last_sent_sig = String::new();

    let connect_manager = || -> Result<GlobalSystemMediaTransportControlsSessionManager, String> {
        GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("Media service unavailable ({:#x})", e.code().0))
    };

    match connect_manager() {
        Ok(m) => manager = Some(m),
        Err(msg) => {
            bus.send(AppEvent::MediaUpdated(MediaSnapshot {
                status: MediaStatus::Error(msg),
                updated_at: Instant::now(),
                ..Default::default()
            }));
        }
    }

    loop {
        // Handle incoming user transport commands immediately, otherwise wake every 750ms
        // to refresh SMTC metadata & timeline cheaply.
        let mut force_refresh = false;
        match rx.recv_timeout(Duration::from_millis(750)) {
            Ok(cmd) => {
                if cmd == MediaCommand::RetryConnect {
                    bus.send(AppEvent::MediaUpdated(MediaSnapshot {
                        status: MediaStatus::Connecting,
                        updated_at: Instant::now(),
                        ..Default::default()
                    }));
                    match connect_manager() {
                        Ok(m) => {
                            manager = Some(m);
                            last_sent_sig.clear();
                            force_refresh = true;
                        }
                        Err(msg) => {
                            bus.send(AppEvent::MediaUpdated(MediaSnapshot {
                                status: MediaStatus::Error(msg),
                                updated_at: Instant::now(),
                                ..Default::default()
                            }));
                        }
                    }
                } else if let Some(ref mgr) = manager {
                    if let Ok(session) = mgr.GetCurrentSession() {
                        match cmd {
                            MediaCommand::PlayPause => {
                                let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.get());
                            }
                            MediaCommand::Next => {
                                let _ = session.TrySkipNextAsync().and_then(|op| op.get());
                            }
                            MediaCommand::Previous => {
                                let _ = session.TrySkipPreviousAsync().and_then(|op| op.get());
                            }
                            MediaCommand::RetryConnect => {}
                        }
                        thread::sleep(Duration::from_millis(90));
                        force_refresh = true;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if let Some(ref mgr) = manager {
            let snap = match mgr.GetCurrentSession() {
                Ok(session) => {
                    read_session_snapshot(&session, &mut last_track_key, &mut last_art, &mut art_rev)
                }
                Err(_) => {
                    last_track_key.clear();
                    last_art = None;
                    MediaSnapshot {
                        status: MediaStatus::Empty,
                        updated_at: Instant::now(),
                        ..Default::default()
                    }
                }
            };

            let sig = format!(
                "{:?}|{}|{}|{}|{}|{}",
                snap.status,
                snap.title,
                snap.artist,
                snap.app_name,
                snap.artwork_revision,
                (snap.position_secs as i64)
            );
            if force_refresh || sig != last_sent_sig {
                last_sent_sig = sig;
                bus.send(AppEvent::MediaUpdated(snap));
            }
        }
    }

    unsafe {
        RoUninitialize();
    }
}
