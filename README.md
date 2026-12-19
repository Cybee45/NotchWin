# NotchWin (Rust / Windows 11)

Native Windows 11 MacBook-style Dynamic Notch & Island built in pure Rust using Direct2D 1.1, DirectWrite, DirectComposition, WASAPI, WinRT SMTC, and Antigravity Lifecycle Hooks.

## Highlights

- **MacBook-Style Blank Idle Notch:** Sits unobtrusively as a matte obsidian hardware cutout at the top-center of your screen when Antigravity is closed and no media or alerts are active.
- **Antigravity Pixel Dragon Mascot:** Automatically wakes up whenever `Antigravity.exe` is running (breathing, blinking, tail wag, curious glance, wing flutter, sleepy curl after 45s). Click the dragon anytime to pet it.
- **Live Antigravity Lifecycle Integration (`notchwin-hook`):** Connects via official `~/.gemini/config/hooks.json` hooks:
  - Animates forward-leaning aerodynamic flight + waving tail + pixel sparks when the agent is thinking or running tools, showing a contextual **Stop/Pause** icon button.
  - Expands an alert banner when the agent asks a question (`ask_question`) or awaits plan approval, showing **Open Antigravity** and a contextual **Apply/Proceed** icon button.
  - Celebrates with a joyful hop + pixel confetti when a turn finishes.
- **Media, Volume & Notifications:** Live WinRT Now Playing controls with real-time WASAPI loopback FFT spectrum visualizer, native Volume HUD with mute shake, and Windows notification / audio device / power banners.
- **Zero-Interference Click-Through:** Combines `WS_EX_LAYERED | WS_EX_TRANSPARENT` tightly outside the visible notch silhouette so top-edge browser tabs, window chrome, and scroll wheel events never get blocked.

## Security & System Safety

- **Zero global keyboard/mouse hooks:** Never uses `SetWindowsHookEx(WH_KEYBOARD_LL)` or `GetAsyncKeyState`.
- **Zero kernel drivers:** Runs 100% in standard user mode (no `WinRing0`, no elevation required).
- **Zero registry writes & zero network calls:** Configuration persists locally to `%APPDATA%\NotchWin\config.json`, and optional auto-launch uses a standard per-user Startup folder shortcut (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\NotchWin.lnk`).
- **Low-overhead GPU composition:** Allocates only a `540 x 250` DIP top-center DirectComposition surface and drops to idle sleep (`0%` CPU) when settled.

## Controls & Shortcuts

- **Hover top notch:** Smoothly expands into `Agent`, `Media`, and `Alerts` tabs (scroll wheel switches tabs).
- **Right-click notch or System Tray icon:** Switch `Notch Mode` / `Island Mode`, toggle `Antigravity Dragon Mascot`, toggle `Blank Notch When Idle`, toggle `Launch at Windows Login`, toggle `Hide from Screen Capture`, send a sample notification, hide/show, or exit.
- **`Ctrl + Alt + Space`:** Toggle expanded keyboard navigation mode (`Tab` / `Shift+Tab`, `Enter` / `Space`, `Escape`).
- **`Ctrl + Alt + N`:** Hide or show the notch.

## Build & Run

Requires Rust (`stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`) on Windows 11.

```powershell
cargo test --bin notchwin
cargo build --release --bins
.\target\release\notchwin.exe
```

This builds two binaries:
- `target\release\notchwin.exe` (Windows GUI subsystem overlay app)
- `target\release\notchwin-hook.exe` (Console helper binary invoked by Antigravity lifecycle hooks)

### Optional: Antigravity Lifecycle Hooks (`~/.gemini/config/hooks.json`)

Point the hook events (`SessionStart`, `PreInvocation`, `PostInvocation`, `PreToolUse`, `PostToolUse`, `Stop`) to your built `notchwin-hook.exe`:

```json
{
  "hooks": {
    "SessionStart": [{ "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" SessionStart" }] }],
    "PreInvocation": [{ "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PreInvocation" }] }],
    "PostInvocation": [{ "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PostInvocation" }] }],
    "PreToolUse": [{ "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PreToolUse" }] }],
    "PostToolUse": [{ "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PostToolUse" }] }],
    "Stop": [{ "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" Stop" }] }]
  }
}
```
