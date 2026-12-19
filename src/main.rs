#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod events;
mod island;
mod physics;
mod render;
mod system;
mod window;

use crate::config::AppConfig;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, BOOL, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_reduced_motion_enabled() -> bool {
    let mut anim_enabled = BOOL(1);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut anim_enabled as *mut BOOL as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    ok && !anim_enabled.as_bool()
}

fn parse_demo_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--demo-state" {
            return args.next();
        }
    }
    None
}

fn main() {
    // Ultra-fast CLI path for official Antigravity Lifecycle Hooks (finishes in ~3-5ms, zero GUI init!)
    if let Some(exit_code) = system::antigravity::try_run_hook_cli() {
        std::process::exit(exit_code);
    }

    let demo_state = parse_demo_arg();

    unsafe {
        // Ensure crisp Per-Monitor V2 DPI scaling on 125%/150%/200% displays
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // Single-instance guard (skipped only during short demo captures)
    let mutex_handle = if demo_state.is_none() {
        let name = wide_null("Local\\NotchWin_SingleInstance_v1");
        let h = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok() };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            if let Some(handle) = h {
                unsafe { let _ = CloseHandle(handle); }
            }
            unsafe { CoUninitialize() };
            return;
        }
        h
    } else {
        None
    };

    let config = AppConfig::load();
    let reduced_motion = is_reduced_motion_enabled();

    if let Err(err) = window::overlay::run_overlay(config, reduced_motion, demo_state) {
        eprintln!("NotchWin error: {err:?}");
    }

    if let Some(handle) = mutex_handle {
        unsafe {
            let _ = CloseHandle(handle);
        }
    }
    unsafe {
        CoUninitialize();
    }
}
