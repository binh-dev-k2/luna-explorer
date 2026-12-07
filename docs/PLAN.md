# Luna Explorer: Kế hoạch bản Native (Rust, không Tauri/WebView)

Mục tiêu: file manager Windows **cực mượt, cực nhẹ**, có đủ tính năng tương đương FileSmash (filesmash.app). Viết bằng Rust, UI tự vẽ bằng GPU.

> **Ranh giới bắt buộc:** học **tính năng và kỹ thuật**, KHÔNG sao chép tên, logo, icon, hình minh họa, chữ trong UI, hay bố cục pixel-y-hệt của FileSmash. Luna phải có **ngôn ngữ thiết kế riêng** (màu, typography, icon, animation). Không dịch ngược hay dùng lại code/binary của họ.

---

## 0. Những gì đã quan sát được ở FileSmash (bản Beta v0.32)

**Kiến trúc (qua file cài và API có trong exe)**
- 4 process: `Filesmash.exe` (app chính, ~100 MB private RAM), `filesmash_launcher.exe` (thường trú, ~3 MB), `filesmash_preview_broker.exe` (preview trong sandbox), `filesmash_admin_helper.exe` (chỉ chạy khi cần quyền admin).
- Render: `D3D11CreateDevice` + `DCompositionCreateDevice2` + `DWriteCreateFactory`; nền mica/acrylic qua `DwmSetWindowAttribute`/`SetWindowCompositionAttribute`.
- Sandbox: `CreateAppContainerProfile`, `CreateRestrictedToken`, Job Object, `SetProcessMitigationPolicy`, `UpdateProcThreadAttribute`.
- Hệ thống file: `FindFirstFileExW`, `ReadDirectoryChangesW`, `CancelSynchronousIo`, giữ `Zone.Identifier` (Mark-of-the-Web).
- Tích hợp shell: `IShellWindows` (nhiều khả năng dùng cho "Show in folder"), CLSID `{52205fd8…}` + `opennewwindow` (Win+E), `RegisterHotKey` (launcher).
- Thư viện bên thứ 3: chỉ có miniz và zlib infback9 (ZIP/Deflate64).
- Khi rảnh: **CPU 0%, đọc/ghi đĩa 0 MB/s.**

**Tính năng UI**
- Sidebar: Home, Network, Recycle Bin, Quick access, This PC (thanh dung lượng ổ), Favorites, "sidebar pages" (nhiều trang sidebar), thu gọn thành thanh mảnh.
- Home: thẻ Quick Access, thẻ ổ đĩa có thanh % dung lượng. Gõ phím ở Home là tìm kiếm (khi đã bật index).
- Thanh trên: Back/Forward/Up/Refresh, breadcrumb, ô Search, nút Preview, Settings.
- Tiêu đề thư mục: tên + "tổng dung lượng • số file • số thư mục", và hàng nút thao tác (Cut, Copy, Paste, Rename, Delete, Share, Tag).
- 4 chế độ xem: Details (cột Name, Tags, Date Modified, Type, Size, có size thư mục), Large Grid, Extra-Large Grid (thumbnail), Column View (Miller columns + preview).
- Thanh trạng thái: "Loaded • N items • 1 selected X MB", Group by, Sort by, chọn chế độ xem.
- Preview pane bên phải (ảnh, Office qua preview handler đã cài, PDF) + "Auto-open preview". Quick Preview bằng Space mở cửa sổ riêng.
- Menu chuột phải tự vẽ: Open, Open with, Set as desktop background, Open in terminal, Refresh, App extensions (submenu shell extension, ghim được), Compress to ZIP, Add file to…, Share, Copy as path, Properties, cộng hàng Cut/Copy/Paste/Rename/Delete ở dưới.
- Tab: Open tab in new window, Open in new tab, **Split view**, Close tab, Reopen closed tab (Ctrl+Shift+T).
- Launcher Ctrl+Space: cửa sổ kính mờ, tìm app/file, thứ tự học theo thói quen, Enter mở, Ctrl+Enter mở vị trí, gợi ý phím ở dưới.
- Settings (panel trượt bên phải): Density, sort/group chung, Smooth scrolling, Reduce motion, Theme; thumbnail, trạng thái cloud sync, hidden items, folder sizes, cache thumbnail, recent folders, tags, sidebar pages, folder bar; Search everywhere with an index (**mặc định tắt**), Index options, history; Launcher; Quick preview bằng Space, auto preview, thumbnail PDF từ internet, Office preview handler; app extensions trong menu, quick actions, duyệt ZIP, xác nhận Recycle Bin; tích hợp: When starts, Map network drive, Default file manager, Show in folder từ app khác, Mở thư mục Desktop, Start with Windows, **Restore Windows Explorer**.

---

## 1. Kiến trúc Luna Native

### 1.1 Workspace (Cargo)
```
luna/
├─ crates/
│  ├─ luna-core/        # TÁI DÙNG từ src-tauri: fs/, search/, shell/, model, error, settings (bỏ phụ thuộc tauri)
│  ├─ luna-render/      # D3D11 + DirectComposition + Direct2D/DirectWrite, quản lý device/swapchain/surface
│  ├─ luna-ui/          # toolkit retained-mode nhỏ: layout, widget, input, animation, theme, a11y (UIA)
│  ├─ luna-app/         # Filesmash-like app: cửa sổ, tab, view, sidebar, settings → luna.exe
│  ├─ luna-launcher/    # process thường trú siêu nhẹ + launcher Ctrl+Space → luna-launcher.exe
│  ├─ luna-preview/     # preview broker chạy trong AppContainer → luna-preview.exe
│  ├─ luna-admin/       # helper elevated cho thao tác cần admin → luna-admin.exe
│  └─ luna-ipc/         # định nghĩa message + named pipe (bincode/postcard), versioned
└─ xtask/               # build, đóng gói, ký, bench
```
- **Tái dùng tối đa backend Rust hiện có** (`fs/list.rs`, `watch*.rs`, `size*.rs`, `search/*`, `shell/*`, `default_explorer*`, `launch_args.rs`): bỏ `tauri::ipc::Channel` → thay bằng trait `Sink<T>` hoặc `crossbeam_channel`. Phần này đã có test, giữ nguyên test.
- Toàn bộ frontend Svelte bị bỏ; logic thuần (sort, format, virtual math, rubberband, selection, tab history, i18n, theme) **port sang Rust** kèm test.

### 1.2 Stack render (chọn sẵn, không đổi nếu chưa hỏi)
- **`windows` crate (windows-rs)** trực tiếp. Không dùng framework UI bên ngoài.
- D3D11 device (BGRA, fallback WARP) → DirectComposition visual tree → mỗi vùng là một `IDCompositionSurface`, vẽ bằng **Direct2D 1.1** (`ID2D1DeviceContext`), chữ bằng **DirectWrite** (cache `IDWriteTextLayout` theo (text, font, width)).
- Cuộn: nội dung list nằm trên visual riêng, cuộn bằng **transform của DirectComposition** (GPU, không vẽ lại), chỉ vẽ thêm các hàng mới lộ ra. Đây là bí quyết để cuộn 240 Hz.
- Animation: bằng DirectComposition animation (`IDCompositionAnimation`) hoặc timer theo `DwmFlush`/vsync. Có "Reduce motion".
- Nền cửa sổ: Mica/Acrylic qua `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)` (Win11), fallback màu đặc trên Win10.
- DPI: Per-Monitor V2, mọi kích thước tính bằng DIP.
- **Chỉ vẽ khi có thay đổi** (dirty region). Không có vòng lặp render liên tục. Rảnh = 0 frame.

### 1.3 luna-ui (toolkit nhỏ, đủ dùng)
- Retained tree, layout flex/stack đơn giản, hit-test, focus, keyboard navigation, IME (TSF hoặc `WM_IME_*`) cho ô nhập (address bar, rename, search, tiếng Việt Telex phải gõ đúng).
- Widget: Button, IconButton, TextInput, Breadcrumb, Tabs, Sidebar tree, **VirtualList** (fixed row), **VirtualGrid**, ColumnView, Splitter, Menu/ContextMenu tự vẽ, Tooltip, Toggle, Slider, Panel trượt, Toast, Dialog.
- Theme token (giống Phase 9 cũ): màu, radius, density, font. Theme JSON người dùng, validate chặt.
- **Accessibility**: UI Automation provider (`IRawElementProviderSimple`, …) tối thiểu cho list, button, input để Narrator đọc được. Có thể làm sau M3 nhưng **bắt buộc trước khi phát hành**.
- Icon: bộ icon SVG riêng của Luna → render qua `ID2D1SvgDocument` hoặc rasterize sẵn theo DPI. Icon file lấy từ shell (`SHGetFileInfoW`/`IShellItemImageFactory`), cache theo extension.

### 1.4 Mô hình process
| Process | Vai trò | Quyền |
|---|---|---|
| `luna.exe` | Cửa sổ chính, UI, listing, index | user thường |
| `luna-launcher.exe` | Thường trú (tùy chọn "Start with Windows"), giữ hotkey Ctrl+Space, nhận Win+E/mở thư mục rồi đánh thức `luna.exe` (hoặc giữ sẵn một cửa sổ ẩn để mở tức thì) | user thường, RAM < 10 MB |
| `luna-preview.exe` | Thumbnail, preview handler (Office, PDF), đọc nội dung file | **AppContainer**, không mạng, Job Object giới hạn RAM/CPU, kill khi treo |
| `luna-admin.exe` | Thao tác cần admin (ghi vào Program Files…), chỉ chạy khi người dùng đồng ý UAC | elevated, sống ngắn |
- IPC: named pipe có ACL chỉ cho user hiện tại, message có version và giới hạn kích thước, validate mọi dữ liệu nhận về.

---

## 2. Budget hiệu năng (bắt buộc, đo trên bản release)
| Chỉ số | Mục tiêu |
|---|---|
| Rảnh (30 giây sau khi mở) | CPU 0%, Disk 0 MB/s, 0 frame được vẽ |
| RAM `luna.exe` đang xem 1 thư mục | < 60 MB private |
| RAM `luna-launcher.exe` | < 10 MB |
| Cold start → frame đầu tiên | < 150 ms (có launcher thường trú: < 50 ms) |
| Mở thư mục 100k file | frame đầu < 100 ms, cuộn không rớt frame ở 144/240 Hz |
| Đổi thư mục liên tục | không bao giờ hiện kết quả cũ; thread cũ được hủy (`CancelSynchronousIo` cho SMB) |
| Kích thước bộ cài | < 8 MB |

---

## 3. Lộ trình (mỗi mốc có acceptance, làm xong mới sang mốc sau)

**M0: Spike kỹ thuật (go/no-go, 1 tuần)**
- Một cửa sổ Win32 + DComp + D2D + DirectWrite vẽ VirtualList 100k hàng giả (icon + 4 cột text). Cuộn bằng transform của DComp. Mica backdrop. Per-Monitor DPI.
- Đo: FPS khi cuộn nhanh trên màn 144/240 Hz, CPU/GPU, RAM, CPU lúc rảnh.
- **Acceptance**: cuộn không rớt frame, rảnh CPU 0%, RAM < 40 MB. Không đạt thì **dừng lại báo cáo**, không cố.

**M1: Khung app + duyệt thư mục**
- Tách `luna-core` từ `src-tauri` (giữ test pass). Cửa sổ chính: titlebar tùy chỉnh (snap layout Win11 qua `WM_NCHITTEST` trả `HTMAXBUTTON`), sidebar, breadcrumb, Back/Forward/Up/Refresh, Details view, sort, selection (click/Ctrl/Shift/rubberband), keyboard nav, đổi thư mục có generation + cancel, icon từ shell.

**M2: Thao tác file & shell**
- Copy/Move/Delete/Rename/New qua `IFileOperation` (luna-core đã có), clipboard tương thích Explorer, kéo thả OLE vào/ra (`IDropTarget`/`DoDragDrop`), menu chuột phải tự vẽ + submenu "App extensions" lấy từ `IContextMenu` (có ghim), Properties, Open with, Open in terminal, Copy as path, undo/redo.

**M3: Views, preview, tabs**
- Large/Extra-large grid (thumbnail qua `luna-preview.exe`), Column View (Miller), Preview pane, Quick Preview (Space) bằng `IPreviewHandler` **chạy trong luna-preview**, tabs (mở trong cửa sổ mới, reopen closed), **split view**, group by, tags (lưu local hoặc ADS, chọn một cách và giải thích), header tổng dung lượng, thanh trạng thái.
- Định dạng đồ họa vector/layer (`.psd`, `.ai`, `.eps`) và Office/video dùng lại Windows shell thumbnail/preview handlers đã cài trên máy (hoặc tắt tiếng video bằng cách dùng khung hình tĩnh khi bật Mute video).

**M4: Home, tìm kiếm, launcher**
- Home (Quick Access, ổ đĩa, gần đây), tìm kiếm MFT/USN từ luna-core (index **tắt mặc định**, lưu index xuống đĩa, IO priority thấp), gõ ở Home là tìm, `luna-launcher` Ctrl+Space (app từ Start Menu/AppsFolder + file, xếp hạng học theo thói quen, Enter/Ctrl+Enter).

**M5: Settings, theme, i18n, tích hợp Windows**
- Panel Settings đủ các nhóm (mục 0). Theme sáng/tối/hệ thống + theme JSON, density, reduce motion. Ngôn ngữ Việt/Anh + file JSON. Default file manager (logic `default_explorer*` có sẵn), Show in folder qua `IShellWindows` (nghiên cứu, **không hook/inject**), mở thư mục Desktop, Start with Windows, **Restore Windows Explorer**. ZIP (duyệt + giải nén an toàn, chống Zip Slip/zip bomb, giữ MotW).

**M6: Đóng gói & phát hành**
- Installer per-user không UAC (NSIS hoặc WiX per-user, hoặc MSIX — đề xuất, chờ quyết), ký số qua biến môi trường, auto-update có chữ ký, gỡ sạch, UIA accessibility đạt mức cơ bản, `docs/INSTALL.md`, GitHub Actions release draft.

---

## 4. Luật cho AI thực hiện (bổ sung GEMINI_PROMPT.md)
- Làm **đúng mốc được giao**, gửi kế hoạch trước, chờ "OK".
- Mọi `unsafe` (rất nhiều COM/D2D) phải có `// SAFETY:`; bọc COM trong wrapper an toàn, không rò `HRESULT` lên tầng UI.
- Không thêm crate ngoài danh sách nếu chưa hỏi. Được phép: `windows`, `windows-core`, `crossbeam-channel`, `rayon`, `serde`, `serde_json`, `thiserror`, `nucleo-matcher`, `postcard`/`bincode`, `image` (chỉ khi cần), `tempfile`/`criterion` (dev).
- **Cấm** WebView, Electron, Tauri, framework UI bên ngoài (egui, iced, slint, gpui…) trừ khi M0 thất bại và tôi đồng ý đổi hướng.
- Mỗi mốc: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace -j 2` (với `TMP=D:\tmp`), bench liên quan, đo budget mục 2, báo cáo theo mẫu, **dán output thật, cấm bịa số**.
- Không ghi HKLM. Không hook/inject vào process khác. Không sao chép tài sản/thiết kế của FileSmash.
