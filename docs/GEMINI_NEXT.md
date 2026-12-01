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
- `crates/luna-app/src/app.rs`: struct `App` + `render()` ở `chrome.rs`. Input: `input.rs`, `host_impl.rs` (bảng message). Vẽ hàng: `paint_rows.rs`, `grid.rs`. Sidebar: `sidebar.rs` (pure) + `sidebar_ctl.rs`. Settings: `settings_panel.rs` + `settings_ctl.rs`, `display.rs` (tuỳ chọn lưu file). Menu riêng: `ctxmenu.rs` + `ctxmenu_ctl.rs`. Launcher: `launcher*.rs`. Undo: `undo_ctl.rs`.
- `crates/luna-core/src/`: `list.rs` (liệt kê thư mục), `ops.rs` + `ops_track.rs` (copy engine, undo), `thumbs.rs` + `thumb_proc.rs` (thumbnail ở process phụ), `preview_handler.rs`, `archive.rs`, `shellx.rs`, `settings.rs` (`%LOCALAPPDATA%\Luna\settings.ini`), `winreg.rs` (chỉ HKCU), `install.rs`, `update.rs`, `default_fm.rs`.
- Overlay toàn cửa sổ: `scene.paint_overlay(...)`. Popup nhỏ (gợi ý, menu, khung chọn): `scene.paint_popup(...)` (chỉ một popup một lúc).

---

## Việc 0 (làm trước): kiểm tra và hoàn thiện phần Nhóm A đang dở (chưa commit)
Cây làm việc đang có code **đã build, 122 test pass, clippy sạch nhưng CHƯA test trên app thật**:
- `rubber.rs`: kéo chuột từ khoảng trống để chọn bằng khung (Ctrl = đảo chọn, tự cuộn ngoài mép).
- `undo_ctl.rs` + `luna-core/ops_track.rs`: Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) cho đổi tên, di chuyển, sao chép, tạo thư mục, nén ZIP, xoá vào Thùng rác (khôi phục bằng cách chuyển file `$R…` về chỗ cũ và xoá `$I…`).
- Menu chuột phải: Open with, Compress to ZIP / Extract all (`archive.rs`, dùng `tar.exe` của Windows), Share (verb `Windows.ModernShare`), Set as desktop background (chỉ ảnh).
- `quicklook.rs` + `quicklook_ctl.rs`: **Space** mở cửa sổ Quick Preview (preview handler của Windows chạy ngoài process cho PDF/Word/Excel/HTML; ảnh và text tự vẽ bằng GDI). Esc/Space đóng, mũi tên chuyển file. Khung xem trước bên phải giờ là **Alt+P**.

### Sửa trước các lỗi từ code review (bắt buộc, theo thứ tự)
1. **[Bảo mật, đã kiểm chứng] Tên file bị `tar.exe` hiểu thành tuỳ chọn** (`crates/luna-core/src/archive.rs`, `compress`). Tên file được nối ngay sau `-C dir`, nên một file tên `--version` khiến tar in phiên bản thay vì nén, và một file tải về tên `--use-compress-program=...` có thể chạy chương trình lạ. Sửa: thêm đối số `--` trước danh sách tên (`cmd.arg("--").args(names)`). Viết test: một file tên `--version` phải nằm trong ZIP (liệt kê bằng `tar -t -f`).
2. **[Treo giao diện] Compress/Extract chạy đồng bộ trên luồng giao diện** (`crates/luna-app/src/extras_ctl.rs`, `file_command`). Chuyển sang thread nền và trả kết quả bằng channel + `PostMessageW` (theo mẫu `run_op` trong `actions.rs`, hoặc gửi qua `ops_tx` với `Job::Normal` để được ghi vào lịch sử Undo). Xong thì reload và chọn file ZIP / thư mục vừa tạo. Thanh trạng thái hiện "Compressing…" / "Extracting…" (có bản tiếng Việt) trong lúc chạy.
3. **[Hiệu năng] Quick Preview mở lại handler mỗi lần vùng chọn đổi** (`app.rs`, `change_selection` → `quicklook_follow`; `quicklook.rs`, `show`). Hiện mở lại cả khi vẫn là file cũ, kể cả mỗi lần rê chuột lúc kéo khung, và `Previewer::open` (COM ngoài process + `DoPreview`) cùng `preview::load` chạy đồng bộ trên luồng giao diện. Sửa:
   - bỏ qua nếu đường dẫn không đổi;
   - chờ ~150 ms khi vùng chọn đổi liên tục (timer một lần, huỷ khi đổi tiếp; không để timer chạy mãi);
   - không đổi preview trong lúc kéo khung (`self.rubber.is_some()`), chỉ đổi khi thả chuột;
   - phần dự phòng (`preview::load`) chạy ở thread nền, có generation để bỏ kết quả cũ.
4. **[Hiệu năng] Kéo khung với Ctrl chậm khi thư mục lớn** (`crates/luna-app/src/rubber.rs`, `apply_rubber`). `hits.contains` và `base.contains` trên `Vec` cho mỗi phần tử là O(n·m) mỗi lần rê chuột. Đổi sang `HashSet<usize>` (tạo `base` thành set một lần lúc bắt đầu kéo). Thêm unit test cho hàm tính vùng chọn kiểu Ctrl (tách thành hàm pure).
5. **[Thấp] Undo/Redo lỗi giữa chừng thì mất mục lịch sử** (`crates/luna-app/src/undo_ctl.rs`, `file_result`; `crates/luna-core/src/ops_undo.rs`, `apply_inverse` dùng `?`). Sửa:
   - `apply_inverse` trả về cả phần đã làm được khi một bước lỗi, ví dụ `Result<Tracked, (CoreError, Vec<Change>)>` hoặc thêm `OpOutcome::Failed`;
   - khi Undo lỗi: những gì chưa hoàn tác được trả lại ngăn Undo, phần đã hoàn tác được thì đưa vào ngăn Redo. Redo lỗi thì làm ngược lại;
   - viết test: hoàn tác di chuyển 2 file, xoá tay file thứ hai trước khi Undo, phải còn đúng 1 mục chưa hoàn tác trong lịch sử.
6. `crates/luna-app/src/app.rs` đang 395/400 dòng. Nếu cần thêm field (generation, timer…) thì gom vào struct riêng hoặc tách module trước.

Sau khi sửa: `cargo fmt --all`, `cargo clippy -j 2 --all-targets -- -D warnings`, `cargo test -j 2` phải sạch, dán output thật.

Yêu cầu:
1. Chạy app, test từng mục trên một thư mục tạm (tạo trong `D:\tmp`, không dùng thư mục cá nhân, không thao tác trong `C:\Windows`). Đặc biệt kiểm tra: Quick Preview với một file `.pdf`/`.docx` thật (tự tạo bằng PowerShell nếu cần), phím Esc khi handler đang giữ focus, kéo khung khi danh sách cuộn, Ctrl+Z sau khi xoá rồi kiểm tra file thật sự quay về.
2. Sửa lỗi phát hiện được. Đã biết: kéo thả vào thư mục do shell thực hiện nên **chưa** vào lịch sử Undo, ghi rõ trong báo cáo, không cần sửa ở việc này.
3. **Không** bấm thử "Set as desktop background", "Default file manager" hay "Install" trên máy thật nếu chưa được đồng ý (đổi cài đặt người dùng).
4. Báo cáo + chờ OK để commit.

## Việc 1: Sidebar (phần cuối Nhóm A)
- **Thùng rác trong Luna**: mục "Recycle Bin" ở sidebar mở một chế độ xem ảo (liệt kê qua shell namespace `FOLDERID_RecycleBinFolder`/`IShellFolder`, không phải đường dẫn file). Cột: Tên, Vị trí gốc, Ngày xoá, Kích thước. Lệnh: Khôi phục, Xoá vĩnh viễn (có xác nhận), Dọn sạch Thùng rác (có xác nhận, dùng `SHEmptyRecycleBinW`). Cập nhật khi Thùng rác thay đổi.
- **Network**: mục mở `shell:NetworkPlacesFolder` bằng Explorer (chưa cần duyệt mạng trong Luna); nếu gõ `\\máy\share` ở thanh địa chỉ thì Luna duyệt được như thư mục thường (kiểm tra lỗi truy cập hiển thị rõ ràng).
- **Thu gọn sidebar** thành thanh icon (Ctrl+B và nút ở cuối sidebar), lưu trạng thái trong settings.
- Test: logic pure (bố cục sidebar thu gọn, hit-test) có unit test; liệt kê Thùng rác có test chạy thật với một file tạm bị xoá vào thùng rồi khôi phục.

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
