# Arsitektur Teknis NotchWin

Dokumen ini menjelaskan rancangan internal **NotchWin**, mulai dari pipeline grafis GPU Windows 11, mekanisme click-through, sistem fisika animasi, hingga komunikasi antar-proses (*IPC*) untuk integrasi Antigravity.

---

## 1. Ringkasan Aliran Data

```text
[ Layanan Latar Belakang ]           [ Antigravity IDE ]
  - SMTC Media (WinRT)                 - Lifecycle Hooks (hooks.json)
  - Volume Core Audio (WASAPI)                |
  - Audio Loopback FFT (rustfft)              v
  - Notifikasi & Audio Device        [ notchwin-hook.exe ] (Console CLI, ~3-5 ms)
  - Monitor Antigravity.exe                   |  WM_COPYDATA (timeout 50 ms)
            |                                 v
            +---------> [ EventBus (mpsc + PostMessage WM_APP_EVENT) ]
                                              |
                                              v
                       [ IslandModel (src/island/state.rs) ]
                         - State machine visual & visibilitas tombol kontekstual
                         - Fisika pegas Second-Order Dynamics
                         - Animator & partikel Maskot Naga Pixel
                                              |
                                              v
                       [ RenderEngine (src/render/engine.rs & draw.rs) ]
                         - Direct3D 11 -> Direct2D 1.1 + DirectWrite
                         - DirectComposition SwapChain -> DWM Windows 11
```

---

## 2. Pipeline Grafis GPU & Komposisi Jendela

### Jendela Overlay Kompak (`540 x 250` DIP)
Alih-alih membuat jendela transparan selebar layar penuh (`1920 x 1080` atau `4K`) yang boros VRAM dan sering mengganggu manajemen fokus aplikasi lain, NotchWin hanya mengalokasikan jendela *top-center* berukuran tetap **`540 x 250` DIP** (otomatis diskalakan tajam mengikuti DPI layar lewat `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`).

### Direct3D 11 + Direct2D 1.1 + DirectComposition
- **Inisialisasi Perangkat (`src/render/engine.rs`):** Membuka perangkat Direct3D 11 dengan dukungan BGRA (akselerasi hardware, otomatis *fallback* ke WARP software rasterizer jika GPU tidak mendukung).
- **DirectComposition (`WS_EX_NOREDIRECTIONBITMAP`):** SwapChain DXGI dengan mode alpha *premultiplied* ditempelkan langsung ke visual tree DirectComposition. Hasilnya adalah pinggiran kurva Bezier yang mulus dengan anti-aliasing sub-piksel serta bayangan lembut tanpa artefak *haloing*.
- **Geometri Poni Cekung (`src/render/draw.rs`):** Pada `Notch Mode`, bagian kiri dan kanan atas poni membentuk kuping cekung (*concave top fillet*) yang melengkung halus ke tepi layar atas. Seluruh konten di dalam poni dipotong rapi menggunakan `ID2D1DeviceContext::PushLayer` dengan *geometric mask* berbentuk kontur poni itu sendiri.

---

## 3. Mekanisme Click-Through Presisi di Windows 11

Pada jendela `WS_EX_NOREDIRECTIONBITMAP` milik DirectComposition, flag `WS_EX_TRANSPARENT` saja **tidak cukup** untuk meloloskan klik mouse dan roda scroll ke aplikasi lain di bawahnya.

NotchWin menyelesaikan hal ini di `src/window/overlay.rs` (`set_click_through`):
1. `IslandModel::interaction_rect()` menghitung persegi panjang batas ketat yang tepat membungkus bagian hitam poni yang sedang terlihat (tanpa margin luar saat kompak).
2. Sebuah timer polling kursor ringan berjalan setiap 33 ms (`GetCursorPos` memakan < 1 mikrodetik).
3. Ketika kursor berada **di luar** `interaction_rect()`, NotchWin memasang **`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`** sehingga seluruh klik, klik kanan, dan roda scroll tembus 100% ke aplikasi di belakangnya (seperti tab Chrome/Edge atau tombol jendela).
4. Ketika kursor masuk **ke dalam** `interaction_rect()`, kedua flag `WS_EX_LAYERED` dan `WS_EX_TRANSPARENT` dilepas sehingga poni dapat menerima klik, drag slider volume, dan scroll perpindahan tab tanpa mencuri fokus jendela aktif (`WS_EX_NOACTIVATE`).

---

## 4. Adaptive Frame Pacing (`0%` CPU Saat Idle)

NotchWin tidak menjalankan render loop 60 FPS terus-menerus. Method `IslandModel::tick(dt)` mengembalikan enum `TickPace`:

- **`TickPace::Sleep`:** Digunakan saat poni dalam kondisi diam (*Blank Idle Notch*, atau tidak ada animasi pegas, spektrum, maupun partikel). Seluruh timer animasi dimatikan (`KillTimer`), sehingga proses tertidur penuh di `GetMessageW` dengan pemakaian CPU **`0%`**.
- **`TickPace::LowFps` (~7 FPS):** Digunakan saat maskot naga pixel sedang dalam kondisi santai (`AgentIdle`) tanpa interaksi aktif, cukup untuk animasi bernapas, berkedip, dan goyang ekor yang halus dengan beban daya sangat rendah.
- **`TickPace::HighFps` (60 FPS):** Aktif hanya selama transisi pegas membuka/menutup, visualisator spektrum audio menyala, HUD volume tampil, atau maskot naga sedang terbang / merayakan / di-pet.

---

## 5. Mesin Fisika & State Machine

### Second-Order Dynamics (`src/physics/second_order.rs`)
Lebar dan tinggi poni digerakkan oleh persamaan diferensial orde kedua dengan parameter frekuensi natural (`f`), rasio redaman (`z`), dan respons awal (`r`):
- `SpringPreset::EXPAND`: Membuka cepat dengan sedikit *overshoot* elastis.
- `SpringPreset::CONTRACT`: Menutup rapat dan terkendali tanpa memantul berlebihan.
- `SpringPreset::HUD_POP`: Respons instan untuk HUD Volume dan banner notifikasi.
- `SpringPreset::REDUCED_MOTION`: Transisi redaman kritis tanpa pantulan saat pengguna mengaktifkan *Reduced Motion* di Windows.

Stabilitas numerik dijamin dengan *sub-stepping* tetap sehingga animasi tidak pernah meledak meski terjadi jeda frame (*frame spike*).

### Visibilitas Tombol Aksi Agent (`src/island/state.rs`)
Tombol kontrol pada tab **Agent** dan banner kompak dibangun secara dinamis di `rebuild_controls()` berdasarkan `AgentPhase` yang bersifat saling eksklusif:
- **`is_agent_working()`** (`Thinking | ToolRunning`): Hanya menampilkan `ControlAction::AgentStop` (ikon kotak merah).
- **`is_agent_awaiting_user()`** (`WaitingQuestion | WaitingApproval`): Hanya menampilkan `ControlAction::AgentProceed` (ikon panah hijau).
- **Fase lain** (`Offline | Idle | Done | Error`): Kedua tombol ikon disembunyikan sepenuhnya.

---

## 6. Maskot Naga Pixel & Atlas GPU

- **Data Sprite (`src/render/dragon_data.rs`):** Menyimpan 14 frame piksel artikulasi menghadap ke kanan pada kanvas **`32 x 28`** (format BGRA premultiplied): pose idle, bernapas, berkedip, goyang ekor, menoleh penasaran, kepakan sayap spontan, tidur/mengantuk, 4 tahap terbang condong ke depan dengan gelombang ekor, siaga menunggu input, melompat gembira, dan ekspresi senang saat di-pet.
- **Render Tajam (`src/render/dragon.rs`):** Seluruh frame diunggah sekali ke GPU sebagai `ID2D1Bitmap1` dan digambar menggunakan `D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR` sehingga setiap piksel tetap tajam tanpa buram bilinear pada semua tingkat DPI.
- **Sistem Partikel Deterministik:** Menghasilkan percikan energi saat terbang, partikel tanda seru saat menunggu jawaban, konfeti saat selesai, dan hati merah muda saat diklik.

---

## 7. Integrasi Antigravity & Protokol IPC

Komunikasi antara Antigravity dan NotchWin memanfaatkan dua mekanisme resmi:

1. **Deteksi Kehadiran Aplikasi (`src/system/antigravity.rs`):**
   - Memindai daftar proses secara berkala lewat Win32 `CreateToolhelp32Snapshot` untuk mendeteksi `Antigravity.exe`.
   - Saat tombol `Open Antigravity` atau `Apply` diklik, `focus_antigravity_window()` mencari jendela utama Antigravity lewat `EnumWindows`, memulihkan jika diminimalkan (`SW_RESTORE`), dan mengangkatnya ke depan (`AllowSetForegroundWindow` + `SetForegroundWindow`).
2. **Lifecycle Hooks & Kontrol Stop (`src/bin/notchwin-hook.rs`):**
   - Dipisahkan menjadi binary konsol tersendiri (`notchwin-hook.exe`) karena `notchwin.exe` memakai `#![windows_subsystem = "windows"]` yang tidak melekatkan `stdout` konsol.
   - Membaca payload JSON dari `stdin`, mendeteksi pemanggilan `ask_question` serta `ArtifactMetadata.RequestFeedback == true`, lalu mengirim payload ringkas ke jendela `NotchWinOverlayClass` via `SendMessageTimeoutW(..., WM_COPYDATA, ..., 50 ms)`.
   - Saat pengguna menekan tombol **Stop/Pause** di NotchWin, `notchwin.exe` menulis flag `stop_requested: true` beserta timestamp ke `%APPDATA%\NotchWin\agent_control.json`.
   - Pada pemanggilan hook berikutnya (`PreToolUse`, `PreInvocation`, atau `PostInvocation`) dalam rentang TTL 20 detik, `notchwin-hook.exe` mengonsumsi flag tersebut (langsung mereset ke `false` agar tidak memengaruhi giliran berikutnya) dan mengembalikan kontrak JSON resmi Antigravity (`{"decision":"deny",...}` atau `{"injectSteps":[...],"terminationBehavior":"terminate"}`).
