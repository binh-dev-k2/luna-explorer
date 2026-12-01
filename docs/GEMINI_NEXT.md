# Prompt cho Gemini: làm tiếp Luna Explorer

Bạn tiếp quản **Luna Explorer**, một file manager Windows viết bằng Rust thuần, UI tự vẽ bằng GPU (D3D11 + DirectComposition + Direct2D/DirectWrite qua crate `windows` 0.62). Không có WebView/Tauri. Đọc kỹ `README.md` và `docs/PLAN.md` (mục 0 là danh sách tính năng FileSmash cần đạt, mục 4 là luật bắt buộc) trước khi làm.

## Luật bắt buộc (vi phạm là làm lại)
1. **Học chức năng, KHÔNG sao chép giao diện** FileSmash (tên, icon, chữ, bố cục y hệt). Luna có ngôn ngữ thiết kế riêng: Mica nhiều lớp, accent của Windows, Segoe UI Variable + Segoe MDL2 Assets.
2. **Không ghi HKLM. Không hook/inject vào process khác.** Mọi tích hợp hệ thống chỉ qua HKCU và có đường tắt/gỡ.
3. Mỗi khối `unsafe` phải có comment `// SAFETY:` nêu đúng bất biến.
4. File `.rs` **≤ 400 dòng**. Quá thì tách module (mẫu: `#[path = "x.rs"] mod x;` bên trong `app.rs`, các file `*_ctl.rs` chứa `impl App`).
5. Không thêm crate ngoài khi chưa hỏi (xem danh sách cho phép trong `docs/PLAN.md` mục 4).
6. **Mọi chuỗi hiển thị mới phải có tiếng Việt**: nhãn cố định thêm vào `crates/luna-app/src/i18n_table.rs`, câu có số/tên viết helper trong `i18n.rs`. Tên file/đường dẫn vẽ bằng `Painter::text_raw` (không dịch). Nhãn menu Win32 dùng `i18n::ts(...)`.
7. Rảnh phải **0% CPU** (không vòng lặp render, không timer chạy mãi). Việc nặng chạy thread nền, kết quả gửi qua channel + `PostMessageW(WM_APP + n)`. Kiểm tra số `WM_APP + n` đang dùng bằng `grep -rn "WM_APP +" crates` trước khi chọn số mới.
8. Thao tác file đi qua copy engine (`IFileOperation`) trong `luna-core/src/ops.rs`, dùng bản `*_tracked` để Undo hoạt động.
9. **Không commit khi chưa được bảo.** Commit theo conventional commits (`feat:`, `fix:`…), chỉ add file liên quan.
10. **Báo cáo phải dán output thật** của lệnh kiểm tra. Cấm bịa số.

## Môi trường build (Windows, Git Bash hoặc PowerShell)
```bash
export TMP='D:\tmp' TEMP='D:\tmp'      # bắt buộc, ổ C gần đầy
taskkill //IM luna.exe //F             # tắt app trước khi build release
cargo fmt --all
cargo clippy -j 2 --all-targets -- -D warnings
cargo test -j 2
cargo build --release -j 2 -p luna-app # target\release\luna.exe
```
Chạy app: `target\release\luna.exe <thư mục>`; đặt `LUNA_TRACE=1` để ghi `luna-trace.log`. Đo CPU rảnh: lấy `Process.CPU` hai lần cách 5 giây, chênh lệch phải ≈ 0.

## Bản đồ code nhanh
- `crates/luna-app/src/app.rs`: struct `App` + `render()` ở `chrome.rs`. Input: `input.rs`, `host_impl.rs` (bảng message). Vẽ hàng: `paint_rows.rs`, `grid.rs`. Sidebar: `sidebar.rs` (pure) + `sidebar_ctl.rs`. Settings: `settings_panel.rs` + `settings_ctl.rs`, `display.rs` (tuỳ chọn lưu file). Menu riêng: `ctxmenu.rs` + `ctxmenu_ctl.rs`. Launcher: `launcher*.rs`. Undo: `undo_ctl.rs`. Kéo khung: `rubber.rs`. Quick Preview: `quicklook*.rs`. Thùng rác: `recycle.rs` + `recycle_ctl.rs`.
- `crates/luna-core/src/`: `list.rs` (liệt kê thư mục), `ops.rs` + `ops_track.rs` (copy engine, undo), `thumbs.rs` + `thumb_proc.rs` (thumbnail ở process phụ), `preview_handler.rs`, `archive.rs`, `ops_undo.rs`, `recycle.rs` + `recycle_info.rs`, `shellx.rs`, `settings.rs` (`%LOCALAPPDATA%\Luna\settings.ini`), `winreg.rs` (chỉ HKCU), `install.rs`, `update.rs`, `default_fm.rs`.
- Overlay toàn cửa sổ: `scene.paint_overlay(...)`. Popup nhỏ (gợi ý, menu, khung chọn): `scene.paint_popup(...)` (chỉ một popup một lúc).

---

## Trạng thái hiện tại (đã review, đạt về code)
- Commit `3c1c34a` đã có: kéo khung chọn (`rubber.rs`), Undo/Redo (`undo_ctl.rs`, `luna-core/ops_track.rs`, `ops_undo.rs`), menu Open with / Compress to ZIP / Extract all / Share / Set as desktop background, Quick Preview (`quicklook*.rs`, Space; khung xem trước là Alt+P), cùng 5 bản sửa từ review đầu tiên.
- **Chưa commit** trong cây làm việc (đã review, fmt/clippy sạch, 137 test pass):
  - Undo gộp theo nhóm, mỗi nhóm một `IFileOperation` (`plan_batches` trong `ops_undo.rs`), giữ tiến độ dở dang khi lỗi.
  - Thùng rác trong Luna: `luna-core/recycle.rs` + `recycle_info.rs` (đọc tên/đường dẫn gốc từ file `$I` v1/v2), `luna-app/recycle.rs` + `recycle_ctl.rs`; mục Network; thu gọn sidebar (Ctrl+B, lưu `sidebar_collapsed`).
- **Chưa có báo cáo test tay** cho bất kỳ phần nào ở trên.

## Việc 0 (làm ngay): test tay, sửa những gì còn thiếu, đề xuất commit

### 0.1 Test tay trên app thật (bắt buộc)
Build release, dùng thư mục tạm trong `D:\tmp` (tạo bằng PowerShell), **không** đụng thư mục cá nhân, **không** thao tác trong `C:\Windows`, **không** bấm Set as desktop background / Default file manager / Install (đổi cài đặt người dùng). Với mỗi mục ghi: bước làm, kết quả, ảnh chụp nếu có lỗi.
1. Kéo khung từ khoảng trống: kiểu chi tiết và kiểu lưới, giữ Ctrl để đảo chọn, kéo quá mép trên/dưới để danh sách tự cuộn, thả chuột ngoài cửa sổ.
2. Undo/Redo: đổi tên → Ctrl+Z → Ctrl+Y; di chuyển 20 file sang thư mục con → Ctrl+Z (phải chỉ hiện một hộp tiến trình); xoá vào Thùng rác → Ctrl+Z (file quay về đúng chỗ, có đuôi); tạo thư mục mới → Ctrl+Z; nén ZIP → Ctrl+Z.
3. Compress to ZIP với một thư mục ~200 MB: cửa sổ không được treo, thanh trạng thái hiện "Compressing…". Extract all một file ZIP.
4. Quick Preview: tạo một `.pdf` (Microsoft Print to PDF hoặc bất kỳ cách nào không cần mạng) và một `.docx` (Word nếu có, nếu không thì bỏ qua và ghi rõ). Space mở, mũi tên chuyển file, Esc khi handler đang giữ focus, Space đóng. Ảnh `.jpg` và file `.txt` phải hiện nội dung tự vẽ.
5. Thùng rác trong Luna: xoá 3 file tạm (một file có tên tiếng Việt, một thư mục) vào Thùng rác, mở mục Recycle Bin ở sidebar:
   - tên hiển thị phải có đuôi, cột Vị trí gốc / Ngày xoá / Kích thước đúng;
   - Khôi phục 1 mục, Xoá vĩnh viễn 1 mục (có hộp xác nhận);
   - **Dọn sạch**: chỉ bấm khi Thùng rác **chỉ có** file tạm của bạn; nếu có file khác của người dùng thì **bỏ qua** bước này và ghi rõ;
   - xoá một file từ Explorer trong lúc đang xem Thùng rác: danh sách phải tự cập nhật.
6. Ctrl+B thu gọn/mở sidebar, bấm nút ở cuối sidebar, tắt app mở lại phải giữ trạng thái. Mục Network mở được.
7. Đo CPU rảnh 5 giây (sau khi mở Thùng rác và Quick Preview) và RAM của `luna.exe`.

### 0.2 Sửa những gì còn thiếu
1. Lỗi nào phát hiện ở 0.1 thì sửa, kèm test nếu là logic pure.
2. Tách bớt các file sát giới hạn để mỗi file còn dư chỗ (**< 360 dòng**), không đổi hành vi: `crates/luna-app/src/model.rs` (396), `crates/luna-core/src/ops_undo.rs` (395), `crates/luna-app/src/input.rs` (393), `crates/luna-app/src/app.rs` (~395, nếu cần thêm field thì gom vào struct con trước).
3. Còn tồn tại từ review (làm nếu thời gian cho phép, ghi rõ nếu chưa làm): `Previewer::open` (preview handler) vẫn chạy trên luồng giao diện nên mở Word/PDF lần đầu có thể khựng. Hướng sửa: tạo handler ở một thread STA riêng không được vì `SetWindow` cần HWND cùng thread; thay vào đó hiện ngay khung "Đang mở…" rồi mới gọi `open` ở message kế tiếp (`PostMessageW` tới cửa sổ Quick Preview), để cửa sổ hiện ra tức thì.
4. Kéo thả file vào thư mục (do shell thực hiện) chưa vào lịch sử Undo: chỉ ghi chú trong báo cáo, không cần sửa.

### 0.3 Báo cáo và đề xuất commit
- Báo cáo theo mẫu ở cuối file, dán output thật của fmt/clippy/test.
- Đề xuất commit (chờ đồng ý, chỉ add file liên quan, message mô tả đúng):
  - `fix: batch undo steps per copy-engine operation`
  - `feat: recycle bin view, network entry and collapsible sidebar`
  - `refactor: split oversized modules` (nếu có tách file)
- Xong và được đồng ý thì chuyển sang Việc 2.

## Việc 2: Nhóm B, các kiểu xem
- **Column view** (Miller columns): các cột thư mục nối nhau, cột cuối có preview; phím trái/phải chuyển cột.
- **Grid cực lớn** + thanh trượt kích thước thumbnail (Ctrl + lăn chuột cũng đổi kích thước), lưu trong settings.
- **Group by** (Loại, Ngày sửa: Hôm nay/Hôm qua/Tuần này/Cũ hơn, Kích thước) chọn ở thanh trạng thái; tiêu đề nhóm thu gọn được.
- **Cột dung lượng thư mục** trong Details (tính nền, huỷ khi đổi thư mục, cache theo đường dẫn + thời gian sửa).
- **Tags** màu cho file: lưu ở `%LOCALAPPDATA%\Luna\tags.db` dạng text đơn giản (giải thích lựa chọn), cột Tags, lọc theo tag ở sidebar.
- **Thanh thao tác** dưới tiêu đề thư mục: Cut, Copy, Paste, Rename, Delete, Share, Tag (icon + tooltip, ẩn chữ khi hẹp).

## Việc 3: Nhóm C, tìm kiếm và launcher
- **Index tìm toàn máy** từ MFT/USN (NTFS), **mặc định tắt**, bật trong Settings; chạy nền ưu tiên IO thấp, lưu index xuống đĩa, cập nhật theo USN journal. Ổ không phải NTFS thì bỏ qua. Gõ chữ ở trang Home là tìm.
- **Launcher học thói quen** (đếm số lần mở, lưu file), Ctrl+Enter mở vị trí chứa file.
- **Process thường trú nhỏ** `luna-launcher` (< 10 MB RAM) tuỳ chọn Start with Windows (HKCU Run), giữ hotkey Win+Alt+E và đánh thức cửa sổ chính.

## Việc 4: Nhóm D, hệ thống và bảo mật
- Chạy process phụ thumbnail/preview trong **AppContainer** + Job Object (giới hạn RAM, không mạng).
- **Helper quyền admin** (`luna-admin`, sống ngắn) khi thao tác bị từ chối quyền: hỏi UAC rồi thực hiện.
- Nút **Restore Windows Explorer** (gỡ mọi đăng ký mặc định của Luna, kể cả khoá CLSID Win+E cũ), **Show in folder** từ app khác (nghiên cứu `IShellWindows`, không hook), Map network drive (`WNetConnectionDialog`), biểu tượng trạng thái OneDrive (thuộc tính `FILE_ATTRIBUTE_PINNED/UNPINNED/RECALL_ON_*`).
- Duyệt file ZIP như thư mục (chỉ đọc) và giải nén an toàn (chống Zip Slip, zip bomb, giữ Mark-of-the-Web).

## Việc 5: Nhóm E, hoàn thiện
- Thanh tiêu đề tự vẽ chứa tab (giữ Snap Layouts Win11 qua `WM_NCHITTEST` trả `HTMAXBUTTON`).
- Settings: density (compact/normal), reduce motion, bật/tắt cuộn mượt, Start with Windows, xác nhận trước khi xoá vào Thùng rác.
- **Accessibility (UI Automation)** tối thiểu cho danh sách, nút, ô nhập để Narrator đọc được.

---

## Cách làm việc
- Làm **một việc mỗi lượt**, theo thứ tự trên. Đầu mỗi việc gửi kế hoạch ngắn (file sẽ sửa/tạo, rủi ro) và **chờ "OK"**.
- Cuối mỗi việc báo cáo theo mẫu:
  1. Đã làm gì (theo từng mục).
  2. Output thật của `cargo fmt --check`, `cargo clippy ... -D warnings`, `cargo test -j 2` (tổng số test pass).
  3. Đã test tay những gì trên app (bước + kết quả), CPU rảnh 5 giây, RAM.
  4. Còn thiếu/rủi ro gì.
- Dọn mọi thư mục test, file `settings.ini` và khoá registry test (`HKCU\Software\LunaTest`) mà bạn tạo ra.
