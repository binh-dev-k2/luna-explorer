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

### Phase 8: Zip, Undo/Redo, This PC/Home, fallback Explorer
Chỉ bắt đầu khi Phase 1–7 đã đạt acceptance và được commit.

**8a. Trang This PC / Home** (`src/components/HomeView.svelte`, path ảo `luna://home`)
- Đây là trang mặc định khi mở app. Gồm: danh sách ổ đĩa (thanh dung lượng, cảnh báo đỏ khi còn < 10% trống), thư mục đặc biệt (Desktop, Downloads, Documents, Pictures, Music, Videos lấy qua `SHGetKnownFolderPath`), mục đã pin, và 20 file gần đây.
- Recent files: đọc file `.lnk` trong `%APPDATA%\Microsoft\Windows\Recent` (resolve qua `IShellLinkW` trên STA, timeout 2s). Chạy nền và hiện dần; nếu lỗi thì ẩn mục này, không chặn trang.
- Command mới: `get_known_folders() -> KnownFolder[]`, `get_recent_files(limit) -> RecentItem[]`.
- **Acceptance**: trang Home hiện ổ đĩa < 100ms; recent files không làm chậm frame đầu tiên.

**8b. Undo/Redo trong app** (`src-tauri/src/fs/history.rs`, `src/lib/stores/history.svelte.ts`)
- Ghi lại mỗi thao tác thành công: rename, move, copy, new item, recycle. Mỗi bản ghi giữ đủ dữ liệu để đảo ngược, ví dụ `{kind:'rename', from, to}`. Copy thì undo bằng cách đưa bản sao vào Recycle Bin. Recycle thì undo bằng cách khôi phục từ Recycle Bin qua `IShellFolder` của `CLSID_RecycleBin`, khớp theo đường dẫn gốc và thời gian xóa.
- Ctrl+Z / Ctrl+Y, giữ tối đa 50 bước, lưu trong RAM (không lưu đĩa).
- **Không cho undo xóa vĩnh viễn.** Trước khi undo phải kiểm tra file đích vẫn tồn tại và chưa bị đổi (mtime). Nếu không khớp thì hiện thông báo lỗi và bỏ qua, **không ghi đè**.
- Command mới: `undo() -> UndoResult`, `redo() -> UndoResult`, `history_peek() -> {canUndo, canRedo, label}`.
- **Acceptance**: rename → Ctrl+Z trả lại tên cũ; recycle 3 file → Ctrl+Z khôi phục đủ 3 file về đúng chỗ; có test trên thư mục tạm (`tempfile`) cho rename/move/copy.

**8c. Zip** (crate mới `zip` có feature `deflate`, **phải hỏi tôi trước khi thêm**; `src-tauri/src/archive/`)
- Duyệt file `.zip` như thư mục, path dạng `C:\a\b.zip\inner\dir`. Ở chế độ này chỉ được đọc: rename, xóa, dán đều bị tắt, hiện badge "Read-only".
- Liệt kê từ central directory, không giải nén; vẫn gửi theo đợt qua `Channel` như `list_dir`.
- Mở file bên trong zip: giải nén file đó vào `%TEMP%\luna\zip\<hash>\` rồi mở bằng `ShellExecuteExW`. Dọn thư mục tạm khi app thoát.
- Menu riêng của app: "Giải nén tại đây", "Giải nén vào thư mục…", "Nén thành .zip". Cả ba chạy nền, có tiến độ và nút hủy.
- **Bảo mật bắt buộc**: chặn Zip Slip (entry có `..`, path tuyệt đối, ký hiệu ổ đĩa). Chặn zip bomb: dừng khi tổng dung lượng giải nén > 20 lần kích thước file nén hoặc > 10GB, hoặc khi có quá 100k entry. Không giải nén ra ngoài thư mục đích. Phải có test cho từng trường hợp.
- Chỉ hỗ trợ `.zip`. Với `.7z`/`.rar`, dùng menu chuột phải native, nơi có extension của 7-Zip/WinRAR nếu máy đã cài.
- **Acceptance**: mở zip 10k entry < 300ms; test Zip Slip và zip bomb đều pass.

**8d. Fallback Explorer**
- Thêm mục "Mở bằng Windows Explorer" (Ctrl+Shift+E) vào menu của app, gọi `explorer.exe /select,"<path>"`. Truyền path dưới dạng argument riêng, **không ghép chuỗi vào lệnh shell**.
- Path ảo app không hỗ trợ (`::{CLSID}`, `shell:`, thiết bị MTP như điện thoại) thì tự động chuyển cho Explorer thật mở.

### Phase 9: Ngôn ngữ mở rộng + tùy chỉnh theme
Có thể làm song song với Phase 8 vì không đụng cùng file. Phải giữ nguyên `src/lib/i18n/` và `theme.svelte.ts` hiện có, chỉ mở rộng thêm.

**9a. Thêm ngôn ngữ bằng file JSON (không cần build lại app)**
- `en.ts` và `vi.ts` vẫn là ngôn ngữ có sẵn trong app. `en` là **ngôn ngữ gốc**: key nào thiếu ở ngôn ngữ khác thì lấy từ `en`, không bao giờ hiện key thô ra UI.
- Thêm script `scripts/export-locale.ts` xuất `en` ra `locales/template.json` để người dùng copy và dịch.
- Ngôn ngữ người dùng thêm: file `%APPDATA%\luna\locales\<code>.json`, ví dụ `ja.json`. Định dạng:
  ```json
  { "meta": { "code": "ja", "name": "日本語", "version": 1, "rtl": false }, "messages": { "sidebar.drives": "ドライブ" } }
  ```
- Rust: `locales.rs` với command `list_locales() -> LocaleMeta[]` và `load_locale(code) -> Record<string,string>`. **Validate bắt buộc**: file ≤ 1MB, `code` khớp regex `^[a-z]{2,3}(-[A-Z]{2})?$`, giá trị phải là string, mỗi giá trị ≤ 2000 ký tự, bỏ qua key lạ (có cảnh báo). Không đọc file ngoài thư mục `locales`.
- Hỗ trợ placeholder `{count}`, `{name}` và số nhiều qua `Intl.PluralRules`. Định dạng ngày, số, dung lượng theo `Intl` của ngôn ngữ đang chọn.
- **Cấm render bản dịch bằng `{@html}`**, vì file JSON do người dùng hoặc người khác cung cấp.
- Settings: chọn ngôn ngữ (đổi ngay, không cần restart), nút "Mở thư mục ngôn ngữ", nút "Tải lại". Nên có thêm cảnh báo "Ngôn ngữ này còn thiếu N chuỗi".
- Nếu `rtl: true` thì đặt `dir="rtl"` trên `<html>`; layout dùng CSS logical properties (`margin-inline-start`...).
- **Acceptance**: thả `ja.json` vào thư mục, bấm Tải lại là thấy ngôn ngữ mới; file JSON hỏng không làm crash app (hiện lỗi, giữ ngôn ngữ cũ); test cho fallback, placeholder, số nhiều và validate.

**9b. Tùy chỉnh màu theme**
- Mọi màu trong UI **phải** lấy từ CSS variables trong `app.css`. Trước khi làm, grep toàn bộ `src/` và thay hết màu hardcode (`#fff`, `rgb(...)`, ví dụ `background: #ffffff` trong PreviewPane) bằng token.
- Danh sách token cố định (không đổi tên sau khi phát hành): `--bg`, `--bg-elevated`, `--sidebar-bg`, `--text`, `--text-muted`, `--accent`, `--accent-text`, `--border`, `--hover`, `--selection`, `--selection-text`, `--danger`, `--warning`, `--success`, `--titlebar-bg`, `--scrollbar`.
- Theme có sẵn: Light, Dark, Theo hệ thống (đọc `prefers-color-scheme` và màu accent Windows qua `UISettings` / registry `HKCU\...\DWM\AccentColor`, chỉ đọc).
- Theme người dùng: `%APPDATA%\luna\themes\<id>.json`
  ```json
  { "meta": { "id": "dracula", "name": "Dracula", "base": "dark", "version": 1 }, "colors": { "--accent": "#bd93f9" } }
  ```
  Token thiếu thì lấy từ theme `base`.
- **Validate màu bắt buộc**: chỉ chấp nhận `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()/rgba()/hsl()/oklch()` qua regex chặt, và chỉ nhận key nằm trong danh sách token. Cấm `url(`, `;`, `}`, `expression` để chặn CSS injection. Áp màu bằng `document.documentElement.style.setProperty(key, value)`, **không** ghép chuỗi vào thẻ `<style>`.
- UI Settings > Giao diện:
  - Chọn theme (có thumbnail xem trước nhỏ).
  - Trình chỉnh sửa: color picker cho từng token, thấy thay đổi ngay. Có nút "Đặt lại token" và "Đặt lại tất cả".
  - Cảnh báo tương phản: tính contrast WCAG giữa `--text`/`--bg` và `--selection-text`/`--selection`. Nếu < 4.5:1 thì hiện cảnh báo vàng (không chặn lưu).
  - Nút "Lưu thành theme mới", "Xuất JSON", "Nhập JSON", "Mở thư mục theme".
  - Tùy chọn thêm: độ bo góc (`--radius` 0–12px), mật độ dòng (Compact 24px / Normal 28px / Comfortable 34px). Row height vẫn cố định trong mỗi chế độ để virtual list không phải đo DOM.
- Áp theme trước frame đầu tiên (đọc settings sớm trong `main.ts`) để không bị chớp trắng khi mở app.
- **Acceptance**: đổi `--accent` thì toàn UI đổi ngay, không cần reload; grep không còn màu hardcode trong `src/components`; theme JSON chứa `url(...)` hoặc key lạ bị từ chối và có báo lỗi rõ ràng; test cho validate màu, fallback `base` và tính contrast.

### Phase 7b: Đặt làm mặc định một cách đơn giản cho người dùng & triển khai nhiều máy
Mục tiêu: người dùng thường **không phải gõ lệnh hay sửa registry**; admin cài cho 100 máy bằng **một lệnh**.

**Người dùng thường (3 chỗ, cùng gọi một hàm `set_default_explorer`)**
1. **Installer NSIS**: thêm trang có checkbox "Đặt Luna làm trình duyệt file mặc định (thay cho Win+E và mở thư mục)", mặc định **không tích**. Nếu tích, cuối quá trình cài chạy `"<exe>" --enable-default-explorer` dưới quyền user hiện tại (không chạy dưới admin, vì sẽ ghi nhầm vào HKCU của admin).
2. **Lần mở đầu tiên**: nếu chưa là mặc định và chưa từng hỏi, hiện một banner nhỏ: "Dùng Luna thay File Explorer?" với 3 nút [Bật] [Để sau] [Không hỏi lại]. Lưu lựa chọn vào settings.
3. **Settings**: một công tắc Bật/Tắt (đã có), kèm trạng thái thực tế đọc từ registry (Đang bật / Đã tắt / Bị app khác chiếm / Đường dẫn cũ) và nút "Sửa" khi trạng thái sai.
- Khi tắt hoặc gỡ app thì mọi thứ trở lại như trước (dùng cơ chế backup/restore đã có).

**Phát hành cho người dùng phổ thông** (mục "triển khai nhiều máy/policy HKLM/ADMX/cài im lặng" trước đây **ĐÃ HỦY**, không làm)
- Mỗi người tự tải bộ cài về máy mình. Cài vào `%LOCALAPPDATA%`, **không cần admin, không hiện UAC**.
- **Cấm ghi HKLM ở mọi nơi** (app, installer, test). Mỗi tài khoản Windows tự chọn riêng qua HKCU.
- Gỡ app từ Settings > Apps: khôi phục registry, xóa thư mục cài, **hỏi** có xóa `%APPDATA%\luna` (settings/theme/ngôn ngữ) không, mặc định giữ.
- `docs/INSTALL.md` (Việt + Anh) cho người dùng thường; GitHub Actions `release.yml` build khi push tag `v*`, tạo **draft** release.

**Bắt buộc để chạy được trên máy khác**
- **Ký số code** (Azure Trusted Signing hoặc chứng chỉ OV/EV) cho exe và bộ cài. Không ký thì mọi máy sẽ bị SmartScreen chặn, và antivirus dễ nghi ngờ app ghi registry chiếm Win+E. Cấu hình `bundle.windows.certificateThumbprint` hoặc `signCommand`, không commit key/secret vào repo.
- **Tự cập nhật** bằng `tauri-plugin-updater` (hỏi tôi trước khi thêm), có kiểm tra chữ ký bản cập nhật. Khi cập nhật, path exe có thể đổi, nên vẫn chạy `sync_moved_exe` để giữ đăng ký.
- WebView2: dùng `webviewInstallMode: embedBootstrapper` để máy chưa có WebView2 vẫn cài được.

**Acceptance**
- Máy sạch: cài bằng double-click, tích checkbox, bấm Win+E là mở Luna. Không phải gõ lệnh nào.
- Cài không hiện UAC; 2 tài khoản Windows trên cùng máy bật/tắt độc lập.
- Gỡ app thì tất cả các key HKCU đều sạch, giá trị cũ được khôi phục; grep toàn repo không còn `HKLM`/`HKEY_LOCAL_MACHINE` ở chỗ ghi.

### Phase 10: Tự cập nhật (auto-update)
Chỉ bắt đầu khi Phase 7b (bản phát hành per-user + `release.yml`) đã xong và đã có ít nhất 1 bản release thật.

**Công nghệ**
- `tauri-plugin-updater` + `tauri-plugin-process` (để restart). Nguồn cập nhật: file `latest.json` đính kèm trong **GitHub Releases**, endpoint `https://github.com/<owner>/<repo>/releases/latest/download/latest.json`.
- **Chữ ký cập nhật** (minisign, tạo bằng `npm run tauri signer generate`) là **khác** với chứng chỉ ký số Windows. Cả hai đều cần:
  - Public key: nằm trong `tauri.conf.json` → `plugins.updater.pubkey` (được commit).
  - Private key và mật khẩu: **chỉ** để trong GitHub Secrets `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Cấm commit. Viết trong `docs/RELEASE.md` cách backup key: mất key thì người dùng cũ **không bao giờ** cập nhật được nữa.
- `bundle.createUpdaterArtifacts: true`. `release.yml` tạo kèm `.sig` và `latest.json`, upload vào draft release. Người phát hành bấm Publish thủ công thì bản cập nhật mới có hiệu lực.

**Hành vi trong app (người dùng luôn được hỏi, không tự cài lén)**
- Kiểm tra khi mở app (chậm 10 giây sau khi khởi động để không làm chậm lúc mở), sau đó mỗi 24 giờ. Có nút "Kiểm tra cập nhật" trong Settings > Giới thiệu.
- Có bản mới: hiện banner nhỏ "Có phiên bản X.Y.Z" kèm [Xem thay đổi] [Cập nhật] [Bỏ qua bản này]. Release notes lấy từ `latest.json`, **hiển thị dạng text thuần hoặc markdown đã sanitize, không `{@html}` thô**.
- Bấm Cập nhật: tải nền, có thanh tiến độ và nút hủy. Tải xong thì hỏi [Khởi động lại ngay] [Để lần sau]. "Để lần sau" thì cài khi người dùng tự đóng app.
- Settings: Tự kiểm tra (Bật/Tắt), Kênh (Stable / Beta, Beta dùng `latest-beta.json` từ pre-release).
- Lỗi mạng hoặc offline: im lặng, ghi log, không hiện lỗi đỏ. Chữ ký sai: **từ chối cài**, hiện cảnh báo, ghi log.
- Không gửi bất kỳ dữ liệu người dùng nào khi kiểm tra cập nhật. Không có telemetry.

**Tương thích với "explorer mặc định"**
- NSIS cài đè ở chế độ passive (`windows.installMode: "passive"` của updater), per-user, **không hiện UAC**.
- Hook NSIS **không** chạy `--cleanup-default-explorer` khi đang cập nhật (`$UpdateMode = 1`, đã có).
- Sau khi cập nhật, lần chạy đầu tiên gọi `sync_moved_exe` để 3 key HKCU (Directory, Drive, CLSID) vẫn trỏ đúng exe mới.
- Settings, theme và ngôn ngữ của người dùng (`%APPDATA%\luna`) giữ nguyên qua các bản cập nhật. Đổi định dạng settings thì phải có migration theo `version` và có test.

**Acceptance**
- Cài bản 0.1.0, publish bản 0.1.1 → app hiện banner → cập nhật → khởi động lại đúng 0.1.1, không hiện UAC.
- Sau cập nhật: Win+E và mở thư mục vẫn mở Luna; settings/theme còn nguyên.
- Sửa 1 byte trong file cài → updater từ chối, có cảnh báo.
- Offline → không có lỗi hiện ra UI.
- Có test cho: so sánh version, bỏ qua bản đã "Bỏ qua", chọn kênh, migration settings.

### Phase 11: Học từ FileSmash (bảo mật preview, workflow, launcher)
Tham khảo: filesmash.app (C++20, Win32, UI vẽ bằng GPU). Làm theo thứ tự 11a → 11e. **11a và 11b ưu tiên cao**, có thể làm ngay sau task hiệu năng.

**11a. Cách ly preview/thumbnail (ưu tiên cao)**
- Tách thành process phụ `luna-preview-host.exe` (binary Rust riêng trong cùng workspace). Mọi thứ đọc nội dung file không tin cậy chạy ở đây: thumbnail (`IShellItemImageFactory`), đọc text, ảnh và metadata cho PreviewPane.
- Process phụ chạy với **restricted token / AppContainer** (hoặc tối thiểu: Job Object, `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, giới hạn RAM 512MB, Low integrity) và không có quyền mạng. Giao tiếp qua named pipe hoặc anonymous pipe, message có giới hạn kích thước.
- Process chính chỉ gửi path và nhận về PNG hoặc text đã cắt. Mỗi job có timeout 5 giây, quá hạn thì kill process phụ rồi tạo lại. Shell handler lỗi hoặc file hỏng **không được làm sập Luna**.
- **Acceptance**: dùng file ảnh hỏng hoặc giả lập handler bị treo thì Luna vẫn chạy, chỉ ô preview đó báo lỗi. Có test kill và restart host.

**11b. An toàn thao tác file (ưu tiên cao)**
- **Mark-of-the-Web**: copy, move hay giải nén file có ADS `Zone.Identifier` thì giữ nguyên ADS đó. Giải nén zip mà file zip có MotW thì mọi file giải ra cũng được gắn MotW (bổ sung vào Phase 8c).
- Chặn copy hoặc move thư mục vào chính nó hay vào thư mục con của nó, báo lỗi rõ ràng.
- Move giữa 2 ổ: chỉ xóa nguồn **sau khi** đích đã được ghi xong và kiểm tra kích thước. Move lỗi giữa chừng thì không xóa gì.
- **Acceptance**: có test trên thư mục tạm cho cả 3 trường hợp.

**11c. Workflow**
- **Tìm ngay từ Home**: đang ở trang Home (8a) mà gõ phím là mở tìm kiếm trên mọi ổ (Phase 6), kết quả có icon/thumbnail, mũi tên lên xuống thì PreviewPane hiện file đang chọn.
- **Split view**: Ctrl+\ chia tab thành 2 khung độc lập (mỗi khung có history và selection riêng). Kéo thả giữa 2 khung = move (Ctrl = copy). F6 chuyển focus giữa 2 khung.
- **Miller columns**: chế độ xem thứ ba bên cạnh Details/Grid. Mỗi cột là một virtual list riêng, cột cuối là preview. Mũi tên trái/phải để đi lên/xuống cấp thư mục.
- **Sidebar thu gọn** thành thanh icon (Ctrl+B).
- **Ghim shell extension**: trong menu chuột phải có mục "Ghim lên menu chính" cho mọi mục lấy từ shell menu. Danh sách ghim lưu trong settings và hiện ở đầu menu, khỏi phải vào "Show more options".

**11d. "Show in folder" từ app khác**
- **Nghiên cứu trước, chưa code.** Các app (Chrome, Edge, VS Code) gọi `SHOpenFolderAndSelectItems`, hàm này không đi qua `Directory\shell\open`. Tìm cách hợp lệ để Luna nhận được yêu cầu này: đăng ký ShellWindows, DDE `Folder\shell\open\ddeexec`, hoặc cách khác. **Cấm** hook/inject vào process khác hay vào explorer.exe. Gửi báo cáo nghiên cứu (cách làm, rủi ro, có tương thích Win10/11 không) và chờ tôi quyết.
- Nếu làm được thì Luna mở thư mục với file được chọn sẵn và hiện preview.

**11e. Launcher Ctrl+Space (tùy chọn, mặc định tắt)**
- Cửa sổ nhỏ không viền, nền acrylic/mica, hiện đè lên mọi app khi bấm phím tắt toàn cục (người dùng tự đổi được; phát hiện xung đột với IME hay PowerToys và báo cho người dùng).
- Tìm app (Start Menu `.lnk`, UWP qua `AppsFolder`) và file (index Phase 6). Thứ tự xếp hạng học từ tần suất mở, lưu local. Có Enter (mở), Ctrl+Shift+Enter (chạy admin, có UAC), Ctrl+C (copy path), ghim hoặc ẩn kết quả.
- Phải dùng chung index với app chính, không dựng index thứ hai. Khi launcher ẩn thì RAM tăng thêm không quá 30MB.

**Quyết định kiến trúc (chưa làm)**
- FileSmash không dùng WebView mà tự vẽ UI bằng GPU. Luna **giữ Tauri**. Chỉ khi task hiệu năng đã xong mà vẫn không đạt budget (RAM tổng < 150MB, cuộn 120Hz không giật với 100k file) thì mới lập đề xuất riêng chuyển UI sang Rust native vẽ bằng GPU (ứng viên: gpui), kèm so sánh chi phí. **Không tự ý bắt đầu viết lại UI.**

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
