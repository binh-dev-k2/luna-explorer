# PROMPT CHO GEMINI: Luna Native, mốc M0 (copy toàn bộ phần dưới)

---

Dự án Luna Explorer **đổi hướng**: bỏ Tauri/WebView, viết lại UI bằng Rust native tự vẽ bằng GPU. Đọc kỹ **`PLAN_NATIVE.md`** (nguồn sự thật mới) và các luật trong **`GEMINI_PROMPT.md`** (vẫn áp dụng, trừ phần nói về Tauri/Svelte). `PLAN.md` cũ chỉ còn giá trị tham khảo cho backend.

## Nhiệm vụ lượt này: CHỈ mốc M0 (spike kỹ thuật, go/no-go)
Mục đích: chứng minh stack **windows-rs + D3D11 + DirectComposition + Direct2D/DirectWrite** cho ra danh sách cuộn cực mượt, cực nhẹ, **trước khi** đầu tư viết cả app.

### Phạm vi
1. Tạo Cargo workspace mới trong thư mục `native/` (KHÔNG đụng vào `src/`, `src-tauri/` hiện có):
   - `native/crates/luna-render`: khởi tạo D3D11 device (BGRA support, fallback WARP), `IDCompositionDesktopDevice`, target cho HWND, tạo surface, vẽ bằng `ID2D1DeviceContext`, DirectWrite factory, xử lý device lost (`DXGI_ERROR_DEVICE_REMOVED`) bằng cách tạo lại.
   - `native/crates/luna-spike` (binary): một cửa sổ Win32.
2. Cửa sổ:
   - Per-Monitor DPI Awareness V2. Đổi DPI khi kéo sang màn khác thì vẽ lại đúng.
   - Nền Mica (`DWMWA_SYSTEMBACKDROP_TYPE`) trên Win11, màu đặc trên Win10. Titlebar tùy chỉnh, giữ snap layout Win11 (`WM_NCHITTEST` → `HTMAXBUTTON` cho nút maximize).
3. **VirtualList 100.000 hàng giả**: mỗi hàng có icon (hình chữ nhật màu hoặc 1 icon SVG), cột Name/Date/Type/Size, hàng chẵn lẻ, hover, chọn bằng click và phím mũi tên.
   - Cuộn bằng chuột (kể cả touchpad: `WM_MOUSEWHEEL` với delta nhỏ, cuộn mượt có quán tính), kéo thanh cuộn, PageUp/PageDown/Home/End.
   - **Kỹ thuật bắt buộc:** nội dung nằm trên DComp visual riêng. Cuộn = đổi `SetOffsetY`/transform, **không vẽ lại cả list**. Chỉ vẽ các tile hàng mới lộ ra (tile/strip cache). Cache `IDWriteTextLayout`.
   - **Chỉ vẽ khi có thay đổi**: không có render loop liên tục. Rảnh = 0 frame.
4. Overlay debug (bật bằng F12): FPS, thời gian frame (CPU), số hàng/tile được vẽ trong frame, RAM.

### Đo & báo cáo (bản release)
Dán **số đo thật**. Không đo được thì ghi "CẦN TEST TAY" kèm hướng dẫn tôi tự đo:
| Chỉ số | Mục tiêu |
|---|---|
| CPU khi rảnh 30 giây | 0% (ghi số từ `Get-Process` hoặc Performance Monitor) |
| RAM private | < 40 MB |
| Cuộn nhanh liên tục 10 giây | không rớt frame ở tần số màn hình (ghi FPS min/avg và tần số màn hình) |
| Frame CPU time khi cuộn | < 2 ms trung bình |
| Cold start → frame đầu | < 150 ms |
| Kích thước `luna-spike.exe` (release, strip) | ghi số |

### Luật riêng
- Chỉ dùng crate: `windows`, `windows-core` (+ `criterion` cho bench nếu cần). Muốn thêm gì khác thì **hỏi trước**.
- Bọc COM trong wrapper an toàn. Mọi `unsafe` có `// SAFETY:`. Không `unwrap()` ngoài test.
- File ≤ 400 dòng, hàm ≤ 50 dòng.
- Build/test: `$env:TMP='D:\tmp'; $env:TEMP='D:\tmp'`, `-j 2` (ổ C gần đầy).
- Thiết kế hình ảnh là của Luna: **không** sao chép icon, logo, màu hay chữ của FileSmash.
- Không làm tính năng file thật (listing ổ đĩa, tab, sidebar...) trong M0.

### Quy trình
1. **Gửi kế hoạch trước** (cấu trúc crate, cách tổ chức visual tree, chiến lược tile/strip khi cuộn, cách xử lý DPI và device lost, rủi ro). Chờ tôi gõ "OK".
2. Code → `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace -j 2` → đo → báo cáo theo mẫu trong `GEMINI_PROMPT.md`, kèm bảng đo ở trên và **kết luận GO / NO-GO** có lý do.
3. Commit `feat(native): m0 dcomp/d2d virtual list spike` rồi **dừng**.

Bắt đầu bằng bước 1: **chỉ gửi kế hoạch, chưa viết code.**
