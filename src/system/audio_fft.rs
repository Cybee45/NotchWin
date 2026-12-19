use crate::events::{AppEvent, EventBus};
use rustfft::{num_complex::Complex, FftPlanner};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

const FFT_SIZE: usize = 512;

/// Spawns an on-demand WASAPI loopback audio spectrum thread.
/// Sleeps completely at 0% CPU whenever `active` is false (no audio playing).
pub fn spawn_audio_fft_service(bus: EventBus, active: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("notchwin-fft".into())
        .spawn(move || run_fft_thread(bus, active))
        .expect("spawn audio fft thread");
}

fn run_fft_thread(bus: EventBus, active: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
        .collect();

    loop {
        if !active.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
            continue;
        }

        if let Err(_) = capture_loop(&bus, &active, fft.as_ref(), &hann) {
            // Audio device may have changed or be temporarily unavailable; wait cleanly.
            thread::sleep(Duration::from_millis(600));
        }
    }

    #[allow(unreachable_code)]
    unsafe {
        CoUninitialize();
    }
}

fn capture_loop(
    bus: &EventBus,
    active: &Arc<AtomicBool>,
    fft: &dyn rustfft::Fft<f32>,
    hann: &[f32],
) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let mix_ptr = audio_client.GetMixFormat()?;
        if mix_ptr.is_null() {
            return Ok(());
        }
        let mix: WAVEFORMATEX = *mix_ptr;
        let channels = (mix.nChannels as usize).max(1);
        let bits = mix.wBitsPerSample;

        let buffer_duration_100ns = 500_000; // 50ms ring buffer
        let init_res = audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            buffer_duration_100ns,
            0,
            mix_ptr,
            None,
        );
        CoTaskMemFree(Some(mix_ptr as *const core::ffi::c_void));
        init_res?;

        let capture: IAudioCaptureClient = audio_client.GetService()?;
        audio_client.Start()?;

        let mut mono_ring = Vec::<f32>::with_capacity(FFT_SIZE * 2);
        let mut smoothed = [0.0f32; 8];
        let mut fft_buf = vec![Complex::new(0.0f32, 0.0f32); FFT_SIZE];

        // Logarithmic frequency bin ranges for 8 visual bars (bass to treble)
        const BAND_EDGES: [usize; 9] = [1, 2, 4, 8, 15, 28, 52, 96, 175];

        while active.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(28));

            let mut had_audio = false;
            loop {
                let packet_len = capture.GetNextPacketSize()?;
                if packet_len == 0 {
                    break;
                }
                let mut data_ptr = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;
                capture.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)?;

                if num_frames > 0 && !data_ptr.is_null() && (flags & 0x2) == 0 {
                    had_audio = true;
                    let total_samples = (num_frames as usize) * channels;
                    if bits == 32 {
                        let floats = std::slice::from_raw_parts(data_ptr as *const f32, total_samples);
                        for frame in floats.chunks_exact(channels) {
                            let avg: f32 = frame.iter().copied().sum::<f32>() / (channels as f32);
                            mono_ring.push(avg);
                        }
                    } else if bits == 16 {
                        let ints = std::slice::from_raw_parts(data_ptr as *const i16, total_samples);
                        for frame in ints.chunks_exact(channels) {
                            let avg: f32 = frame.iter().map(|&s| s as f32 / 32768.0).sum::<f32>()
                                / (channels as f32);
                            mono_ring.push(avg);
                        }
                    }
                }
                capture.ReleaseBuffer(num_frames)?;
            }

            if mono_ring.len() >= FFT_SIZE {
                let start = mono_ring.len() - FFT_SIZE;
                for i in 0..FFT_SIZE {
                    fft_buf[i] = Complex::new(mono_ring[start + i] * hann[i], 0.0);
                }
                mono_ring.clear();
                fft.process(&mut fft_buf);

                for b in 0..8 {
                    let lo = BAND_EDGES[b];
                    let hi = BAND_EDGES[b + 1].min(FFT_SIZE / 2);
                    let mut sum = 0.0f32;
                    for k in lo..hi {
                        sum += fft_buf[k].norm();
                    }
                    let avg = sum / ((hi - lo).max(1) as f32);
                    // Gentle perceptual compression so bars stay lively at normal listening volume
                    let weight = 1.0 + (b as f32) * 0.22;
                    let target = ((avg * weight * 0.24).sqrt()).clamp(0.0, 1.0);
                    let alpha = if target > smoothed[b] { 0.55 } else { 0.24 };
                    smoothed[b] = smoothed[b] + (target - smoothed[b]) * alpha;
                }
                bus.send(AppEvent::AudioSpectrum(smoothed));
            } else if !had_audio {
                let mut any_nonzero = false;
                for v in &mut smoothed {
                    *v *= 0.72;
                    if *v < 0.01 {
                        *v = 0.0;
                    } else {
                        any_nonzero = true;
                    }
                }
                if any_nonzero {
                    bus.send(AppEvent::AudioSpectrum(smoothed));
                }
            }
        }

        let _ = audio_client.Stop();
        bus.send(AppEvent::AudioSpectrum([0.0; 8]));
    }
    Ok(())
}
