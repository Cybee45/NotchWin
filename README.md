# NotchWin

**NotchWin** adalah utilitas **Dynamic Notch / Dynamic Island** native untuk **Windows 11** yang ditulis sepenuhnya menggunakan bahasa pemrograman **Rust**. Aplikasi ini menghadirkan poni interaktif bergaya MacBook di tepi atas layar untuk menampilkan notifikasi, kontrol media, spektrum audio real-time, indikator volume, hingga **Maskot Naga Pixel** yang terhubung langsung ke siklus kerja **Antigravity**.

Berbeda dari aplikasi overlay berbasis framework berat atau driver tingkat kernel, NotchWin dirancang dari awal agar **aman, transparan, ultra-ringan (`0%` CPU saat idle)**, dan tidak pernah mengganggu klik atau scroll jendela lain di sekitar tepi atas layar.

---

## Dokumentasi Lengkap

- **Ringkasan & Panduan Cepat:** Halaman ini (`README.md`)
- **Panduan Penggunaan, Setup Hook & Troubleshooting:** [`docs/PANDUAN_PENGGUNAAN.md`](docs/PANDUAN_PENGGUNAAN.md)
- **Arsitektur Teknis, Pipeline GPU & IPC:** [`docs/ARSITEKTUR.md`](docs/ARSITEKTUR.md)

---

## Fitur Utama

### 1. Mode Poni MacBook (`Notch Mode`) & Pulau Melayang (`Island Mode`)
- **Notch Mode (Default):** Menyatu langsung dengan tepi atas layar menggunakan kurva Bezier cekung (*concave fillet*) layaknya poni perangkat keras MacBook.
- **Island Mode:** Berubah mulus menjadi kapsul hitam melayang dengan sedikit jarak dari tepi atas layar.
- **Poni Kosong Saat Idle (`Blank Notch When Idle`):** Saat Antigravity tidak aktif dan tidak ada media/notifikasi, poni tampil bersih berwarna hitam obsidian polos tanpa elemen pengganggu, dengan konsumsi CPU `0%`.
- **Fisika Animasi Pegas:** Semua perubahan ukuran dan transisi tampilan digerakkan oleh *Second-Order Dynamics* yang responsif, halus, serta otomatis menyesuaikan pengaturan *Reduced Motion* Windows.

### 2. Maskot Naga Pixel & Integrasi Langsung Antigravity
- **Bangun Otomatis:** Begitu proses `Antigravity.exe` berjalan, maskot naga pixel 14-frame (`32 x 28` piksel tajam dengan *nearest-neighbor*) langsung muncul di dalam poni menghadap ke kanan tanpa bingkai kotak.
- **Animasi Organik Saat Idle:** Naga bernapas pelan, berkedip, menggoyangkan ekor, menoleh saat kursor mendekat, mengepakkan sayap spontan, hingga meringkuk mengantuk (`Sleepy`) jika diam lebih dari 45 detik. Klik langsung pada naga kapan saja untuk mengelus (*pet*) dan memunculkan partikel hati.
- **Animasi Terbang Saat Agent Bekerja:** Saat agent berpikir (`Thinking`) atau menjalankan tool (`ToolRunning`), naga melayang condong aerodinamis ke depan dengan kepakan sayap 4 tahap, gelombang ekor sinusoidal, serta jejak percikan energi.
- **Notifikasi Pertanyaan & Verifikasi Rencana:** Saat Antigravity menanyakan pilihan (`ask_question`) atau menyiapkan dokumen rencana yang meminta persetujuan (`RequestFeedback`), poni otomatis melebar menampilkan ringkasan pertanyaan/rencana agar pengguna bisa langsung membuka Antigravity.
- **Tombol Aksi Kontekstual (Ikon Saja):**
  - **Tombol Pause/Stop (ikon kotak merah):** Hanya muncul saat agent sedang aktif bekerja (`Thinking` / `ToolRunning`) untuk menghentikan putaran agent saat ini secara aman lewat kontrak resmi Antigravity Hook.
  - **Tombol Apply/Proceed (ikon panah hijau):** Hanya muncul saat agent sedang meminta verifikasi atau jawaban pengguna (`WaitingQuestion` / `WaitingApproval`) untuk langsung memfokuskan jendela Antigravity.
  - **Saat Idle / Selesai:** Tab **Agent** tetap bersih dan hanya menampilkan tombol `Open Antigravity`.
- **Selebrasi Selesai:** Saat agent menuntaskan tugas, naga melompat gembira disertai percikan konfeti pixel.

### 3. Kontrol Media & Visualisator Spektrum Real-Time
- Terhubung langsung ke **Windows System Media Transport Controls (SMTC)** untuk menampilkan judul lagu, artis, aplikasi pemutar (Spotify, YouTube, browser, dll.), sampul album (WIC), progress bar, serta tombol `Previous`, `Play/Pause`, dan `Next`.
- **Visualisator Audio 8-Bar Real-Time:** Menggunakan **WASAPI Loopback** dan transformasi **FFT (`rustfft`)** yang aktif hanya saat audio benar-benar diputar.

### 4. HUD Volume Native & Pusat Notifikasi
- **Volume HUD:** Muncul otomatis saat volume sistem diubah atau dibisukan (*mute*), lengkap dengan animasi getar horizontal saat Mute dan slider volume langsung saat poni diperluas.
- **Notifikasi & Perangkat Sistem:** Menampilkan banner notifikasi aplikasi, notifikasi perpindahan/koneksi perangkat audio, serta status baterai dan pengisian daya.

### 5. Click-Through Presisi Tanpa Mengganggu Layar Utama
- Area transparan dan bayangan di sekitar poni menggunakan kombinasi `WS_EX_LAYERED | WS_EX_TRANSPARENT` yang dikendalikan ketat mengikuti geometri solid poni.
- Saat kursor berada di luar poni, seluruh klik mouse dan roda scroll tembus langsung ke aplikasi di belakangnya (tab browser, bilah judul jendela, tombol tutup, dsb.).

---

## Keamanan & Privasi

NotchWin dibangun untuk memenuhi standar keamanan ketat pada Windows 11 tanpa memicu peringatan antivirus:

| Aspek | Implementasi di NotchWin |
| :--- | :--- |
| **Global Keyboard / Mouse Hook** | **Tidak ada.** Tidak menggunakan `SetWindowsHookEx(WH_KEYBOARD_LL)` maupun `GetAsyncKeyState`. Pintasan global memakai Win32 resmi `RegisterHotKey`. |
| **Driver Kernel / Admin** | **Tidak ada.** Tidak memakai `WinRing0` atau driver apa pun; berjalan 100% di *user-space* tanpa hak Administrator. |
| **Modifikasi Windows Registry** | **Tidak ada.** Pengaturan auto-start menggunakan shortcut standar di `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\NotchWin.lnk`. |
| **Koneksi Jaringan / Telemetri** | **Tidak ada.** Aplikasi bekerja 100% offline dan hanya menyimpan konfigurasi lokal di `%APPDATA%\NotchWin\config.json`. |
| **Konsumsi GPU & CPU** | Surface DirectComposition berukuran kompak (`540 x 250` DIP), bukan overlay layar penuh. Otomatis masuk mode tidur (`0%` CPU) saat animasi diam. |

---

## Prasyarat & Cara Build

### Prasyarat
- **Sistem Operasi:** Windows 11 (x64)
- **Toolchain Rust:** `rustc` & `cargo` versi stabil (mendukung target `x86_64-pc-windows-gnu` maupun `x86_64-pc-windows-msvc`)

### Kompilasi & Menjalankan

```powershell
# 1. Clone repositori
git clone https://github.com/Cybee45/NotchWin.git
cd NotchWin

# 2. Jalankan unit test
cargo test --bin notchwin

# 3. Bangun kedua binary versi release (optimasi penuh)
cargo build --release --bins

# 4. Jalankan NotchWin
.\target\release\notchwin.exe
```

Proses build akan menghasilkan dua file executable di folder `target\release\`:
1. **`notchwin.exe`** (subsistem Windows GUI): Aplikasi utama overlay Dynamic Notch dan ikon System Tray. Tidak membuka jendela terminal saat dijalankan.
2. **`notchwin-hook.exe`** (subsistem Console): Binary ringan khusus untuk dipanggil oleh **Antigravity Lifecycle Hooks** agar bisa menerima payload JSON via `stdin`, mengirim status ke `notchwin.exe` lewat `WM_COPYDATA` (timeout 50 ms), dan membalas `stdout` protojson secara sinkron.

---

## Integrasi Antigravity Lifecycle Hooks (Opsional)

Agar maskot naga dan tombol aksi kontekstual bereaksi real-time terhadap aktivitas agent Antigravity, tambahkan konfigurasi berikut ke `~/.gemini/config/hooks.json` (ganti `C:\\path\\to\\notchwin-hook.exe` dengan lokasi binary hasil build Anda):

```json
{
  "hooks": {
    "SessionStart": [
      { "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" SessionStart" }] }
    ],
    "PreInvocation": [
      { "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PreInvocation" }] }
    ],
    "PostInvocation": [
      { "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PostInvocation" }] }
    ],
    "PreToolUse": [
      { "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PreToolUse" }] }
    ],
    "PostToolUse": [
      { "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" PostToolUse" }] }
    ],
    "Stop": [
      { "hooks": [{ "type": "command", "command": "\"C:\\path\\to\\notchwin-hook.exe\" Stop" }] }
    ]
  }
}
```

Panduan langkah demi langkah dan cara menguji hook tersedia di [`docs/PANDUAN_PENGGUNAAN.md`](docs/PANDUAN_PENGGUNAAN.md).

---

## Kontrol, Pintasan & Menu System Tray

| Aksi / Pintasan | Fungsi |
| :--- | :--- |
| **Arahkan kursor ke poni** | Membuka tampilan penuh dengan tab `Agent`, `Media`, dan `Alerts` |
| **Putar roda scroll di atas poni terbuka** | Berpindah antar tab (`Agent` <-> `Media` <-> `Alerts`) |
| **Klik maskot naga** | Mengelus (*pet*) maskot naga dengan reaksi animasi & partikel hati |
| **Klik kanan poni / ikon System Tray** | Membuka menu pengaturan cepat (lihat daftar di bawah) |
| **`Ctrl + Alt + Space`** | Membuka/menutup mode navigasi keyboard (`Tab` / `Shift+Tab`, `Enter` / `Space`, `Esc`) |
| **`Ctrl + Alt + N`** | Menyembunyikan atau menampilkan kembali poni |

### Opsi di Menu Klik Kanan / System Tray
- **Switch to Island Mode / Notch Mode:** Berpindah antara poni menempel tepi atas atau pulau melayang.
- **Expand / Focus Notch (`Ctrl+Alt+Space`):** Membuka panel kontrol dengan fokus keyboard.
- **Send Sample Notification:** Mengirim notifikasi uji coba untuk melihat animasi banner.
- **Antigravity Dragon Mascot:** Mengaktifkan atau menonaktifkan maskot naga pixel.
- **Blank Notch When Idle (MacBook Style):** Menampilkan poni hitam polos saat idle (jika dimatikan, poni idle menampilkan jam dan indikator baterai).
- **Launch at Windows Login:** Membuat atau menghapus shortcut auto-start di folder Startup pengguna.
- **Hide from Screen Capture:** Menyembunyikan poni dari tangkapan layar/rekaman (`WDA_EXCLUDEFROMCAPTURE`).
- **Hide / Show Notch (`Ctrl+Alt+N`):** Menyembunyikan sementara poni ke tepi atas.
- **Exit NotchWin:** Menutup aplikasi dengan bersih.

---

## Konfigurasi (`%APPDATA%\NotchWin\config.json`)

File konfigurasi dibuat otomatis pada saat pertama dijalankan dan dapat diedit manual jika diperlukan:

| Kunci JSON | Tipe | Default | Keterangan |
| :--- | :--- | :--- | :--- |
| `mode` | `"notch"` \| `"island"` | `"notch"` | Gaya tampilan poni menempel atas atau kapsul melayang |
| `minimal_idle_notch` | `bool` | `true` | `true` untuk poni hitam polos ala MacBook saat idle; `false` untuk menampilkan jam & baterai |
| `enable_dragon_mascot` | `bool` | `true` | Mengaktifkan maskot naga pixel dan integrasi status Antigravity |
| `launch_at_login` | `bool` | `true` | Menyinkronkan shortcut auto-start saat login Windows |
| `hide_from_capture` | `bool` | `false` | Menyembunyikan jendela poni dari rekaman layar / screenshot |
| `expand_on_hover` | `bool` | `true` | Membuka poni otomatis saat kursor diarahkan ke atasnya |
| `show_volume_hud` | `bool` | `true` | Menampilkan HUD volume saat volume sistem berubah |
| `show_notifications` | `bool` | `true` | Menampilkan banner notifikasi Windows |
| `show_audio_device_alerts` | `bool` | `true` | Menampilkan banner saat perangkat audio tersambung/terputus |
| `hover_intent_ms` | `u64` | `45` | Jeda milidetik sebelum poni terbuka saat tersentuh kursor |

---

## Mode Pratinjau UI (`--demo-state`)

Untuk keperluan pengujian visual atau pengembangan tema tanpa harus memicu kondisi sistem asli, jalankan `notchwin.exe` dengan flag `--demo-state`:

```powershell
.\target\release\notchwin.exe --demo-state agent-working
```

Daftar nilai `--demo-state` yang didukung:
- `expanded` : Panel terbuka default dengan fokus keyboard
- `notifications` : Tab Alerts berisi daftar notifikasi contoh
- `banner` : Banner notifikasi perangkat audio tersambung
- `volume` : HUD volume pada level 68%
- `muted` : HUD volume dalam kondisi bisu (*muted*) dengan animasi getar
- `island` : Tampilan mode kapsul melayang (`Island Mode`)
- `agent-working` : Poni kompak saat agent bekerja (naga terbang + tombol Stop/Pause merah)
- `agent-question` : Banner kompak saat agent bertanya ke pengguna (tombol Apply hijau)
- `agent-plan` : Banner kompak saat rencana siap diverifikasi (tombol Apply hijau)
- `agent-tab-idle` : Tab Agent terbuka saat kondisi Idle (hanya tombol `Open Antigravity`)
- `agent-tab-working` : Tab Agent terbuka saat bekerja (`Open Antigravity` + tombol Stop/Pause merah)
- `agent-tab` : Tab Agent terbuka saat verifikasi rencana (`Open Antigravity` + tombol Apply hijau)

---

## Struktur Proyek

```text
NotchWin/
├── Cargo.toml                  # Manifest crate Rust, dependensi Windows API, & profil release
├── Cargo.lock                  # Kunci versi dependensi untuk build yang deterministik
├── README.md                   # Dokumentasi utama berbahasa Indonesia
├── docs/
│   ├── ARSITEKTUR.md           # Dokumentasi teknis pipeline GPU, fisika, IPC, & sprite naga
│   └── PANDUAN_PENGGUNAAN.md   # Panduan penggunaan, integrasi hook, & troubleshooting
└── src/
    ├── main.rs                 # Entry point GUI, Per-Monitor V2 DPI, mutex single-instance
    ├── config.rs               # Model & penyimpanan AppConfig (%APPDATA%\NotchWin\config.json)
    ├── events.rs               # Definisi AppEvent, AgentPhase, snapshot media/power/notifikasi
    ├── bin/
    │   └── notchwin-hook.rs    # Binary CLI konsol untuk Antigravity Lifecycle Hooks
    ├── island/
    │   ├── mod.rs              # Konstanta geometri jendela (540 x 250 DIP) & ekspor state
    │   └── state.rs            # State machine poni, hit-testing kontrol, & unit tests
    ├── physics/
    │   ├── mod.rs              # Ekspor modul fisika
    │   ├── second_order.rs     # Solver pegas Second-Order Dynamics dengan sub-stepping stabil
    │   └── easing.rs           # Fungsi peluruhan eksponensial (exp_decay)
    ├── render/
    │   ├── mod.rs              # Ekspor mesin render
    │   ├── engine.rs           # Inisialisasi D3D11 (Hardware/WARP), D2D1, DWrite, DComp, WIC
    │   ├── draw.rs             # Penggambaran bentuk poni Bezier, semua tab, & ikon vektor
    │   ├── dragon.rs           # Koreografi animasi maskot naga, sistem partikel, & GPU atlas
    │   └── dragon_data.rs      # Data 14 frame sprite naga pixel 32x28 (BGRA)
    ├── system/
    │   ├── mod.rs              # Ekspor layanan integrasi OS
    │   ├── antigravity.rs      # Monitor proses Antigravity.exe, WM_COPYDATA, fokus jendela
    │   ├── audio_fft.rs        # Penangkap audio WASAPI Loopback + spektrum 8-bar rustfft
    │   ├── notifications.rs    # Listener notifikasi Windows & perangkat audio
    │   ├── power.rs            # Pembaca status baterai & pengisian daya
    │   ├── smtc.rs             # Integrasi WinRT System Media Transport Controls
    │   ├── startup.rs          # Pembuat shortcut Startup pengguna via COM IShellLinkW
    │   └── volume.rs           # Integrasi kontrol volume & mute Core Audio (WASAPI)
    └── window/
        ├── mod.rs              # Ekspor modul jendela Win32
        ├── overlay.rs          # WndProc overlay, click-through dinamis, timer adaptif, hotkey
        └── tray.rs             # Ikon System Tray 32x32 prosedural & menu konteks Win32
```
