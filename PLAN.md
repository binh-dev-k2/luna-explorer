# Luna Explorer — Implementation Plan (Tauri v2 + Rust)

Mục tiêu: file explorer cho Windows 10/11 **nhanh hơn File Explorer** khi duyệt & tìm file. Ưu tiên: tốc độ > tương thích > đẹp.

## 0. Nguyên tắc bắt buộc (đọc trước khi code)
1. **Không bao giờ block UI thread.** Mọi I/O chạy trong `tokio::task::spawn_blocking` hoặc thread pool riêng.
2. **Virtual list bắt buộc** cho mọi danh sách file. Chỉ render các dòng đang hiển thị (~50 dòng), kể cả khi thư mục có 200k file.
3. **Không gửi cả thư mục lớn qua IPC một lần.** Stream theo batch 2000 entry qua Tauri `Channel`.
4. **Liệt kê thư mục bằng Win32 API**, không dùng `std::fs::read_dir` + `metadata()` (mỗi file 1 syscall). Dùng `FindFirstFileExW(FindExInfoBasic, FIND_FIRST_EX_LARGE_FETCH)`: lấy name/size/attr/time trong 1 lần.
5. **COM Shell API (context menu, thumbnail, IFileOperation) chỉ gọi khi cần**, trên thread STA riêng, có timeout. Không bao giờ gọi khi đang liệt kê.
6. Icon: cache theo **extension** (không theo file), trừ `.exe/.lnk/.ico` thì cache theo path.
7. Mỗi phase phải chạy được và có test trước khi sang phase tiếp theo.

## 1. Tech stack
| Phần | Chọn |
|---|---|
| Shell | Tauri v2 |
| Frontend | Svelte 5 + TypeScript + Vite (nhẹ, ít re-render hơn React) |
| Virtual list | tự viết (fixed row height 28px) hoặc `@tanstack/svelte-virtual` |
| Style | CSS thuần + CSS variables (không Tailwind cho nhẹ bundle) |
| Rust Win32 | crate `windows` (windows-rs), features: `Win32_Storage_FileSystem`, `Win32_UI_Shell`, `Win32_System_Com`, `Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`, `Win32_System_Ioctl` |
| Async | `tokio` |
| Song song | `rayon` + `crossbeam-channel` |
| Lỗi | `thiserror` |
| Serialize | `serde` |
| Watch thư mục | `notify` (dùng ReadDirectoryChangesW) |
| Search index | `ReadFile` trên `\\.\C:` + `FSCTL_ENUM_USN_DATA` (đọc MFT), lưu trong RAM |
| Fuzzy match | `nucleo-matcher` |
| Ảnh thumbnail | `IShellItemImageFactory` → PNG bằng crate `image` |
| Test | `cargo test`, `vitest`, Playwright cho E2E |

## 2. Cấu trúc thư mục
```
luna-explorer/
├─ src-tauri/
│  ├─ Cargo.toml
│  ├─ tauri.conf.json
│  └─ src/
│     ├─ main.rs            # chỉ gọi lib::run()
│     ├─ lib.rs             # builder Tauri, đăng ký commands, state
│     ├─ error.rs           # AppError (thiserror) + impl Serialize
│     ├─ model.rs           # FileEntry, DriveInfo, SortKey...
│     ├─ fs/
│     │  ├─ list.rs         # FindFirstFileExW, stream batch
│     │  ├─ drives.rs       # GetLogicalDrives, GetVolumeInformationW, GetDiskFreeSpaceExW
│     │  ├─ ops.rs          # copy/move/delete/rename qua IFileOperation
│     │  ├─ watch.rs        # notify watcher, debounce 100ms
│     │  └─ size.rs         # tính size thư mục song song (rayon), cancellable
│     ├─ shell/
│     │  ├─ sta.rs          # thread STA riêng + channel nhận job (CoInitializeEx APARTMENTTHREADED)
│     │  ├─ icon.rs         # SHGetFileInfoW → PNG base64, LRU cache
│     │  ├─ thumb.rs        # IShellItemImageFactory, cache đĩa %LOCALAPPDATA%/luna/thumbs
│     │  ├─ context_menu.rs # IContextMenu + TrackPopupMenuEx native
│     │  └─ open.rs         # ShellExecuteExW
│     ├─ search/
│     │  ├─ mft.rs          # đọc USN/MFT → Vec<Node{name, parent_frn, frn}>
│     │  ├─ index.rs        # build path, update qua USN journal
│     │  └─ query.rs        # nucleo matcher, trả top 500
│     └─ commands.rs        # tất cả #[tauri::command], mỏng, gọi xuống module
└─ src/                     # frontend Svelte
   ├─ lib/
   │  ├─ api.ts             # wrapper invoke() có type
   │  ├─ i18n/              # từ điển & helper đa ngôn ngữ (vi/en)
   │  ├─ stores/            # tabs.ts, selection.ts, settings.ts
   │  └─ utils/format.ts    # size, date
   ├─ components/
   │  ├─ TitleBar.svelte    # custom titlebar (decorations: false)
   │  ├─ Sidebar.svelte     # drives, pinned, quick access
   │  ├─ AddressBar.svelte  # breadcrumb + edit mode + autocomplete
   │  ├─ Toolbar.svelte
   │  ├─ FileList.svelte    # virtual list, details view
   │  ├─ FileGrid.svelte    # virtual grid, thumbnail view
   │  ├─ Tabs.svelte
   │  ├─ StatusBar.svelte
   │  ├─ SearchPanel.svelte
   │  └─ PreviewPane.svelte
   └─ App.svelte
```

## 3. Model dữ liệu (Rust ↔ TS phải khớp)
```rust
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,          // 0 với dir
    pub modified: i64,      // unix ms
    pub created: i64,
    pub attrs: u32,         // FILE_ATTRIBUTE_* (hidden, system, readonly, reparse)
    pub ext: String,        // lowercase, không dấu chấm
}
```
Path đầy đủ = `dir + "\\" + name` (tính ở frontend, không gửi lặp lại).

## 4. Các phase

### Phase 1: Khung app + liệt kê thư mục (MVP)
- `npm create tauri-app@latest` → Svelte + TS. `decorations: false`, custom titlebar.
- `fs/list.rs`:
  - `list_dir(path, channel: Channel<Batch>, cancel: CancellationToken)`.
  - Dùng `FindFirstFileExW(path\\*, FindExInfoBasic, ..., FIND_FIRST_EX_LARGE_FETCH)`, bỏ `.` và `..`.
  - Gom 2000 entry → `channel.send(Batch{ request_id, entries, done:false })`. Cuối cùng gửi `done:true`.
  - Mỗi request có `request_id`; khi user chuyển thư mục khác thì cancel request cũ. Frontend bỏ batch có id cũ.
  - Path dài: prefix `\\?\`.
  - Lỗi (access denied, không tồn tại) → `AppError` có message tiếng Việt thân thiện.
- `drives.rs`: `list_drives()` → letter, label, fs type, total, free, kind (fixed/removable/network/cdrom).
- Frontend: Sidebar (drives), AddressBar (breadcrumb), FileList (virtual, cột: Name/Date/Type/Size), double-click vào thư mục để mở, Back/Forward/Up (Alt+←/→/↑), Backspace.
- Sort ở **frontend** (dữ liệu đã có trong RAM): folder trước, natural sort (`Intl.Collator('vi', {numeric:true})`).
- **Acceptance**: mở `C:\Windows\System32` (~5k+ file) < 150ms đến khi có frame đầu tiên; thư mục test 100k file (script tạo) cuộn 60fps, RAM < 200MB.

### Phase 2: Icon + selection + keyboard
- `shell/sta.rs`: 1 thread STA, nhận job qua `crossbeam_channel`, trả kết quả qua oneshot.
- `icon.rs`: `SHGetFileInfoW(SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES)` theo extension → HICON → DIB → PNG → data URL. LRU 2000 entry.
- Frontend chỉ request icon cho các dòng **đang hiển thị**; gom request mỗi 16ms rồi gọi `get_icons(keys[])` một lần.
- Selection: click, Ctrl+click, Shift+click, Ctrl+A, drag-select (rubber band), phím mũi tên, Home/End, PageUp/PageDown, gõ chữ để nhảy theo tên.
- Enter mở file (`ShellExecuteExW`), F2 rename inline, Delete → Recycle Bin, Shift+Delete xóa hẳn (có confirm).
- **Acceptance**: cuộn nhanh không thấy icon nhấp nháy quá 1 frame; không gọi COM trên main thread.

### Phase 3: Thao tác file
- `ops.rs` dùng `IFileOperation` (trên STA thread): copy, move, delete (FOF_ALLOWUNDO), rename, new folder. Có dialog tiến độ/xung đột native của Windows → không phải tự viết.
- Clipboard: Ctrl+C/X/V tương thích với Explorer thật (`CF_HDROP` + `Preferred DropEffect`).
- Drag & drop: dùng Tauri drag-drop event để nhận file từ ngoài vào; kéo ra ngoài dùng plugin `tauri-plugin-drag` (hoặc `drag` crate).
- `watch.rs`: watch thư mục đang mở, debounce 100ms, gửi diff (added/removed/modified) thay vì reload toàn bộ.
- **Acceptance**: copy 1GB file vào thư mục đang mở thì list tự cập nhật; Ctrl+Z trong Explorer thật undo được thao tác (do IFileOperation).

### Phase 4: Context menu native
- `context_menu.rs`: `SHParseDisplayName` → `IShellFolder::GetUIObjectOf(IContextMenu)` → `QueryContextMenu` → `TrackPopupMenuEx` trên HWND của cửa sổ Tauri → `InvokeCommand`.
- Chạy trên STA thread, timeout 3s (shell extension lỗi không được treo app).
- Thêm menu riêng của app phía trên (Open in new tab, Copy path, Open terminal here).
- **Acceptance**: chuột phải hiện đủ mục của 7-Zip/VS Code/Git như Explorer.

### Phase 5: Tabs + views + preview
- Tabs (Ctrl+T, Ctrl+W, Ctrl+Tab), mỗi tab giữ history riêng. Lưu session vào `%APPDATA%/luna/session.json`.
- View: Details / Grid (thumbnail 96/192px). Thumbnail qua `IShellItemImageFactory::GetImage(SIIGBF_THUMBNAILONLY)`, cache đĩa theo hash(path+mtime), chỉ load cho item đang hiển thị, tối đa 4 job song song.
- Preview pane (Alt+P): ảnh, text/code (5000 dòng đầu), PDF/video (dùng webview native).
- Tính size thư mục (`size.rs`) theo yêu cầu, cancellable, hiển thị dần.
- Show/hide file ẩn, extension; settings lưu JSON.

### Phase 6: Tìm kiếm tức thì (MFT)
- Chỉ bật khi app chạy với quyền admin, hoặc tách thành **service nhỏ** (`luna-indexer.exe`) chạy admin một lần, giao tiếp qua named pipe. Không admin → fallback tìm đệ quy trong thư mục hiện tại bằng `FindFirstFileExW` + rayon.
- `mft.rs`: `CreateFileW("\\\\.\\C:")` → `FSCTL_QUERY_USN_JOURNAL` → lặp `FSCTL_ENUM_USN_DATA` để lấy (FRN, parent FRN, name, attrs). Lưu `Vec` gọn + string interning.
- `index.rs`: build path lazy theo parent chain; cập nhật realtime bằng `FSCTL_READ_USN_JOURNAL` mỗi 1s.
- `query.rs`: `nucleo-matcher`, hỗ trợ `ext:pdf`, `size:>100mb`, `dm:today`, giới hạn 500 kết quả, debounce input 50ms.
- Chỉ index ổ NTFS; ổ khác dùng fallback.
- **Acceptance**: index ổ C (~1–2 triệu file) < 10s, RAM < 300MB, query < 50ms.

### Phase 7: Tích hợp Windows + đóng gói
- Option "Đặt làm explorer mặc định": ghi registry `HKCU\Software\Classes\Folder\shell\open\command` (và `Directory`, `Drive`) trỏ về app với arg `"%1"`. Có nút hoàn tác (xóa key). **Không đụng HKLM.**
- Single instance (`tauri-plugin-single-instance`): mở thư mục mới thì thành tab mới.
- Installer NSIS/MSI qua `tauri build`. Start nhanh: lazy-load SearchPanel/PreviewPane.
- **Acceptance**: Win+E (sau khi đặt mặc định) mở Luna < 300ms cold start.

## 5. API commands (commands.rs)
```
list_dir(path, requestId, channel) -> ()
cancel_list(requestId)
list_drives() -> DriveInfo[]
get_icons(keys: string[]) -> Record<string, string>
get_thumbnail(path, size) -> string | null
open_path(path)
show_context_menu(dir, names[], x, y)
file_op(kind: copy|move|delete|recycle|rename|mkdir, sources[], dest?) -> ()
clipboard_copy(paths[], cut: bool) / clipboard_paste(dest)
watch_dir(path) / unwatch_dir(path)   // event "dir-changed"
dir_size(path, requestId, channel)
cancel_dir_size(requestId)
search(query, scope?) -> SearchHit[]
get/set_settings
```

## 6. Hiệu năng: checklist
- [ ] Release profile: `opt-level=3, lto="fat", codegen-units=1, panic="abort", strip=true`.
- [ ] Không dùng `std::fs::metadata` trong vòng lặp liệt kê.
- [ ] Không `JSON.stringify` cả mảng lớn ở frontend; giữ dữ liệu trong mảng thường, không phải Svelte store sâu (dùng `$state.raw`).
- [ ] Row height cố định, không đo DOM.
- [ ] Font hệ thống (`Segoe UI Variable`), không tải web font.
- [ ] Benchmark bằng `criterion` cho `list_dir`; script tạo thư mục 100k file trong `scripts/gen_test_dir.ps1`.

## 7. Test
- Rust: unit test cho sort/format/query parser, integration test `list_dir` trên temp dir (tempfile crate) có file ẩn, unicode tiếng Việt, path > 260 ký tự, symlink/junction.
- Frontend: vitest cho stores & virtual list math.
- E2E: Playwright/WebDriver (`tauri-driver`): mở thư mục, chọn, rename, xóa vào Recycle Bin.
- Coverage mục tiêu 80% cho phần Rust không phải COM.

## 8. Rủi ro & cách tránh
| Rủi ro | Cách xử lý |
|---|---|
| Shell extension làm treo | Gọi COM trên STA thread riêng + timeout; nếu hang thì kill thread và tạo lại |
| WebView2 render chậm với list lớn | Virtual list + `contain: strict` + `transform` thay vì `top` |
| Đọc MFT cần admin | Indexer service riêng, hoặc fallback |
| Junction loop (`Application Data`) | Không đệ quy vào reparse point khi tính size/tìm |
| OneDrive placeholder bị tải về khi đọc | Chỉ đọc attr, không mở file có `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` |

## 9. Thứ tự giao việc cho AI
Làm **từng phase một**, mỗi phase: code → `cargo clippy -- -D warnings` → `cargo test` → chạy `npm run tauri dev` kiểm tra acceptance → commit `feat: phase N ...`. Không bắt đầu Phase 4/6 trước khi Phase 1–3 đạt acceptance.
