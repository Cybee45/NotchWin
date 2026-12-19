# Panduan Penggunaan & Pemecahan Masalah NotchWin

Dokumen ini memandu pemasangan, penggunaan sehari-hari, konfigurasi Antigravity Hooks, serta solusi cepat jika menemui kendala di Windows 11.

---

## 1. Menjalankan Pertama Kali

1. Bangun aplikasi menggunakan Rust:
   ```powershell
   cargo build --release --bins
   ```
2. Jalankan `target\release\notchwin.exe`.
3. Poni hitam tipis akan langsung muncul di bagian tengah atas layar utama, disertai ikon poni kecil di **System Tray** (pojok kanan bawah taskbar).
4. Secara default, opsi **Launch at Windows Login** aktif dan otomatis membuat shortcut di:
   ```text
   %APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\NotchWin.lnk
   ```
   Shortcut ini merujuk langsung ke file `notchwin.exe` yang sedang dijalankan. Jika Anda memindahkan lokasi `notchwin.exe` ke folder permanen (misalnya `C:\Apps\NotchWin\`), jalankan ulang aplikasi dari lokasi baru tersebut agar shortcut Startup otomatis diperbarui.

---

## 2. Mengenal Status Tampilan Poni

| Kondisi | Tampilan Poni | Aksi yang Tersedia |
| :--- | :--- | :--- |
| **Idle (Antigravity tertutup, tidak ada media)** | Poni hitam polos ala MacBook (atau jam & baterai jika *Blank Notch* dimatikan) | Arahkan kursor untuk membuka panel |
| **Antigravity Aktif (Idle)** | Maskot naga pixel bernapas/berkedip di kiri + status `Idle` / `Sleepy` di kanan | Klik naga untuk mengelus; arahkan kursor untuk tab `Agent` |
| **Antigravity Sedang Bekerja** | Naga terbang condong ke depan + label aksi (`Editing code`, `Running command`, dll.) + 3 titik gelombang + **ikon Stop/Pause merah** | Klik ikon merah untuk menghentikan putaran agent saat ini |
| **Antigravity Menunggu Verifikasi User** | Banner melebar menampilkan pertanyaan atau ringkasan rencana + **ikon Apply hijau** | Klik teks atau ikon panah hijau untuk langsung membuka Antigravity |
| **Antigravity Selesai** | Naga melompat gembira + konfeti selama 3,6 detik | Klik banner untuk membuka Antigravity |
| **Media Diputar** | Sampul album mini + judul lagu + 5 bar spektrum real-time | Arahkan kursor untuk membuka kontrol lengkap `Play/Pause`, `Next`, `Prev` |
| **Volume Diubah / Mute** | HUD volume dengan progress bar dan persentase (bergetar merah saat Mute) | Otomatis menghilang setelah jeda singkat |
| **Notifikasi Masuk** | Banner notifikasi lengkap dengan ikon kategori dan tombol tutup (`X`) | Arahkan kursor untuk menahan banner agar tidak cepat hilang; klik isi banner untuk membuka tab `Alerts` |

---

## 3. Memasang Integrasi Antigravity Hooks

Integrasi ini bersifat opsional. Tanpa hook, maskot naga tetap otomatis muncul saat `Antigravity.exe` dibuka dalam mode idle. Dengan hook terpasang, naga akan bereaksi real-time terhadap setiap langkah kerja agent.

### Langkah Pemasangan
1. Pastikan kedua binary sudah dibangun (`notchwin.exe` dan `notchwin-hook.exe`).
2. Catat lokasi lengkap `notchwin-hook.exe`, contohnya:
   ```text
   C:\Apps\NotchWin\notchwin-hook.exe
   ```
3. Buka atau buat file konfigurasi global Antigravity di:
   ```text
   %USERPROFILE%\.gemini\config\hooks.json
   ```
4. Masukkan konfigurasi berikut (pastikan backslash ditulis ganda `\\` di dalam JSON):
   ```json
   {
     "hooks": {
       "SessionStart": [
         { "hooks": [{ "type": "command", "command": "\"C:\\Apps\\NotchWin\\notchwin-hook.exe\" SessionStart" }] }
       ],
       "PreInvocation": [
         { "hooks": [{ "type": "command", "command": "\"C:\\Apps\\NotchWin\\notchwin-hook.exe\" PreInvocation" }] }
       ],
       "PostInvocation": [
         { "hooks": [{ "type": "command", "command": "\"C:\\Apps\\NotchWin\\notchwin-hook.exe\" PostInvocation" }] }
       ],
       "PreToolUse": [
         { "hooks": [{ "type": "command", "command": "\"C:\\Apps\\NotchWin\\notchwin-hook.exe\" PreToolUse" }] }
       ],
       "PostToolUse": [
         { "hooks": [{ "type": "command", "command": "\"C:\\Apps\\NotchWin\\notchwin-hook.exe\" PostToolUse" }] }
       ],
       "Stop": [
         { "hooks": [{ "type": "command", "command": "\"C:\\Apps\\NotchWin\\notchwin-hook.exe\" Stop" }] }
       ]
     }
   }
   ```
5. Mulai ulang atau buka sesi baru di Antigravity agar konfigurasi hook termuat.

### Cara Menguji Hook Secara Manual (PowerShell)
Anda dapat menguji respon `notchwin-hook.exe` langsung dari terminal saat `notchwin.exe` sedang berjalan:

```powershell
# Simulasikan agent sedang mengedit kode (naga langsung terbang + ikon Stop merah muncul)
'{"hookEventName":"PreToolUse","toolCall":{"name":"edit_file"},"stepIdx":3,"modelName":"Gemini"}' | .\target\release\notchwin-hook.exe PreToolUse

# Simulasikan agent menanyakan pilihan (banner Question + ikon Apply hijau muncul)
'{"hookEventName":"PreToolUse","toolCall":{"name":"ask_question","args":{"questions":[{"question":"Pilih mode tampilan awal?"}]}}}' | .\target\release\notchwin-hook.exe PreToolUse

# Simulasikan agent selesai (naga melompat + konfeti)
'{"hookEventName":"Stop"}' | .\target\release\notchwin-hook.exe Stop
```

---

## 4. Tips Kustomisasi

- **Sensitivitas Hover:** Jika poni terasa terlalu cepat terbuka saat kursor tidak sengaja menyentuh tepi atas layar, ubah nilai `hover_intent_ms` di `%APPDATA%\NotchWin\config.json` dari `45` menjadi `120` atau `180`, lalu mulai ulang NotchWin.
- **Menonaktifkan Hover Otomatis:** Ubah `"expand_on_hover": false` di `config.json` jika Anda hanya ingin membuka poni lewat pintasan `Ctrl + Alt + Space`.
- **Saat Presentasi / Rekam Layar:** Aktifkan **Hide from Screen Capture** lewat klik kanan poni atau System Tray agar poni tidak ikut terekam di OBS, Zoom, atau screenshot.

---

## 5. Pemecahan Masalah (*Troubleshooting*)

### Poni tidak muncul setelah menjalankan `notchwin.exe`
- Periksa ikon **System Tray** di taskbar; mungkin poni sedang dalam status tersembunyi (`Hide Notch`). Tekan **`Ctrl + Alt + N`** atau klik kanan ikon tray lalu pilih **Show Notch**.
- Pastikan hanya ada satu instance yang berjalan (NotchWin memakai mutex `Local\NotchWin_SingleInstance_v1` agar tidak terjadi duplikasi jendela).

### Maskot naga tidak bereaksi saat agent Antigravity berjalan
- Pastikan `Antigravity Dragon Mascot` dicentang di menu klik kanan / System Tray.
- Pastikan lokasi `notchwin-hook.exe` pada `~/.gemini/config/hooks.json` benar dan menggunakan tanda petik ganda bila path mengandung spasi.
- Ingat bahwa perubahan pada `hooks.json` memerlukan sesi baru atau restart Antigravity agar hook baru aktif.

### Visualisator spektrum audio tidak bergerak saat musik diputar
- Pastikan audio keluar melalui perangkat pemutaran default Windows (*Default Render Endpoint*), karena WASAPI Loopback memantau perangkat output utama.
- Jika aplikasi pemutar tidak mendukung Windows SMTC, spektrum audio hanya muncul saat sesi media terdeteksi aktif oleh Windows.

### Cara menghapus NotchWin sepenuhnya
1. Klik kanan ikon NotchWin di System Tray -> matikan centang **Launch at Windows Login** -> pilih **Exit NotchWin**.
2. Hapus folder binary/project NotchWin dan (opsional) hapus folder konfigurasi `%APPDATA%\NotchWin\`.
3. Jika Anda memasang hook, hapus entri `notchwin-hook.exe` dari `~/.gemini/config/hooks.json`. Tidak ada entri Registry maupun driver sistem yang perlu dibersihkan.
