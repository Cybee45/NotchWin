use crate::config::IslandMode;
use crate::events::WM_TRAY_ICON;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
};

pub const MENU_TOGGLE_MODE: u32 = 1001;
pub const MENU_TOGGLE_EXPAND: u32 = 1002;
pub const MENU_TEST_NOTIF: u32 = 1003;
pub const MENU_HIDE_CAPTURE: u32 = 1004;
pub const MENU_TOGGLE_HIDE: u32 = 1005;
pub const MENU_TOGGLE_MINIMAL_IDLE: u32 = 1006;
pub const MENU_TOGGLE_STARTUP: u32 = 1007;
pub const MENU_TOGGLE_DRAGON: u32 = 1008;
pub const MENU_EXIT: u32 = 1099;

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
    added: bool,
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Generates a crisp 32x32 self-contained tray icon depicting a dark top notch silhouette
/// so the compiled `.exe` needs zero external icon assets.
fn create_notch_hicon() -> HICON {
    const SIZE: i32 = 32;
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: SIZE,
        biHeight: -SIZE, // top-down DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    unsafe {
        let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let color_bmp: HBITMAP = match CreateDIBSection(
            None,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        ) {
            Ok(b) => b,
            Err(_) => return HICON::default(),
        };

        if !bits_ptr.is_null() {
            let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (SIZE * SIZE) as usize);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let fx = x as f32 + 0.5;
                    let fy = y as f32 + 0.5;
                    // Outer screen frame (rounded square)
                    let dx = (fx - 16.0).abs() - 11.0;
                    let dy = (fy - 16.0).abs() - 10.0;
                    let outer_d = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)) - 3.0;

                    // Inner top notch capsule
                    let nx = (fx - 16.0).abs() - 5.5;
                    let ny = (fy - 9.0).abs() - 2.5;
                    let notch_d = (nx.max(0.0).hypot(ny.max(0.0)) + nx.max(ny).min(0.0)) - 2.0;

                    let color: u32 = if outer_d <= 0.0 {
                        if notch_d <= 0.0 {
                            // Pure dark notch
                            0xFF_09_09_0B
                        } else if outer_d > -1.8 {
                            // Clean silver bezel border
                            0xFF_E4_E4_E7
                        } else {
                            // Subtle translucent slate interior
                            0xFF_27_27_2A
                        }
                    } else {
                        0x00_00_00_00
                    };
                    pixels[(y * SIZE + x) as usize] = color;
                }
            }
        }

        let mask_bmp = CreateBitmap(SIZE, SIZE, 1, 1, None);
        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&icon_info).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        hicon
    }
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let hicon = create_notch_hicon();
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = hicon;

        let tip = "NotchWin (Dynamic Notch)";
        for (i, ch) in tip.encode_utf16().take(127).enumerate() {
            nid.szTip[i] = ch;
        }

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, hicon, added }
    }

    pub fn show_context_menu(
        &self,
        mode: IslandMode,
        minimal_idle: bool,
        dragon_mascot: bool,
        launch_at_login: bool,
        hide_from_capture: bool,
        hidden: bool,
    ) -> Option<u32> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;

            let mode_label = match mode {
                IslandMode::Notch => wide_null("Switch to Island Mode (Floating Pill)"),
                IslandMode::Island => wide_null("Switch to Notch Mode (Top Bezel)"),
            };
            let expand_label = wide_null("Expand / Focus Notch (Ctrl+Alt+Space)");
            let test_label = wide_null("Send Sample Notification");
            let dragon_label = wide_null("Antigravity Dragon Mascot");
            let minimal_label = wide_null("Blank Notch When Idle (MacBook Style)");
            let startup_label = wide_null("Launch at Windows Login");
            let capture_label = wide_null("Hide from Screen Capture");
            let hide_label = if hidden {
                wide_null("Show Notch (Ctrl+Alt+N)")
            } else {
                wide_null("Hide Notch (Ctrl+Alt+N)")
            };
            let exit_label = wide_null("Exit NotchWin");

            let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_MODE as usize, PCWSTR(mode_label.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_EXPAND as usize, PCWSTR(expand_label.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, MENU_TEST_NOTIF as usize, PCWSTR(test_label.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING | if dragon_mascot { MF_CHECKED } else { MF_UNCHECKED },
                MENU_TOGGLE_DRAGON as usize,
                PCWSTR(dragon_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | if minimal_idle { MF_CHECKED } else { MF_UNCHECKED },
                MENU_TOGGLE_MINIMAL_IDLE as usize,
                PCWSTR(minimal_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | if launch_at_login { MF_CHECKED } else { MF_UNCHECKED },
                MENU_TOGGLE_STARTUP as usize,
                PCWSTR(startup_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | if hide_from_capture { MF_CHECKED } else { MF_UNCHECKED },
                MENU_HIDE_CAPTURE as usize,
                PCWSTR(capture_label.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_HIDE as usize, PCWSTR(hide_label.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT as usize, PCWSTR(exit_label.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            if cmd.0 > 0 {
                Some(cmd.0 as u32)
            } else {
                None
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let mut nid = NOTIFYICONDATAW::default();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = 1;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if !self.hicon.is_invalid() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}
