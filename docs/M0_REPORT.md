# M0 Report: DirectComposition + Direct2D virtual list spike

**Kết luận: GO**, kèm điều chỉnh budget RAM (xem bên dưới).

## Đã làm
- Workspace `native/` với 2 crate:
  - `luna-render`: tạo D3D11 (hardware, fallback WARP) → D2D device → `IDCompositionDesktopDevice` → DirectWrite; helper `draw_surface` vẽ vào DComp surface an toàn (có clip và clear vùng cập nhật); phát hiện device lost.
  - `luna-spike`: cửa sổ Win32 `WS_EX_NOREDIRECTIONBITMAP`, Per-Monitor DPI V2, Mica + title bar tối, danh sách 100.000 hàng giả.
- Kỹ thuật cuộn: toàn bộ danh sách là **một `IDCompositionVirtualSurface`** cao `100k × row_h`. Mỗi frame chỉ vẽ **các hàng mới lộ ra** (`missing_ranges`), `Trim` phần đã ra khỏi vùng giữ lại, và cuộn bằng **`SetOffsetY2` của visual** (GPU dịch, không vẽ lại). Offset làm tròn số nguyên để chữ không bị mờ.
- Chỉ vẽ khi có thay đổi: khi rảnh, vòng lặp chặn ở `GetMessageW`; khi có animation thì chạy theo vsync bằng `DwmFlush`. `WM_PAINT` được validate để Windows không gửi lại liên tục.
- Cuộn mượt có quán tính (exponential smoothing), kéo thanh cuộn, phím mũi tên/PageUp/PageDown/Home/End, click chọn, hover, overlay F12 (FPS, frame CPU, số hàng vẽ, RAM, startup).
- Chế độ `--bench [file]`: warm-up 2 giây, cuộn 24.000 px/s trong 10 giây (dội ở hai đầu), nằm yên 30 giây, ghi báo cáo rồi tự thoát.
- Kiểm tra: `cargo fmt --check` ✅, `cargo clippy --workspace --all-targets -- -D warnings` ✅ (0 cảnh báo), `cargo test --workspace` ✅ **15 test pass**.

## Số đo (bản release, GPU thật, màn 120 Hz, chạy `--bench`)
| Chỉ số | Mục tiêu M0 | Lần 1 (margin 24 hàng) | Lần 2 (margin 8 hàng) | Đạt? |
|---|---|---|---|---|
| CPU khi rảnh 30 giây | 0% | 0.007% | 0.007% | ✅ |
| Cuộn 24k px/s, FPS trung bình | = tần số màn hình | 118.6 / 120 | 119.2 / 120 | ✅ |
| FPS thấp nhất | – | 62.9 | 66.6 | ⚠️ |
| Frame trễ > 1.5 vsync | 0 | 40 / 1186 (3.4%) | 33 / 1193 (2.8%) | ⚠️ |
| Frame CPU trung bình / p99 | < 2 ms | 1.43 / 3.58 ms | 1.41 / 3.53 ms | ✅ (trung bình) |
| Số hàng vẽ mỗi frame | – | 5.8 | 5.8 | – |
| RAM private | < 40 MB | 56.2 MiB | 55.6 MiB | ❌ |
| Cold start → frame đầu | < 150 ms | 268 ms | 246 ms | ❌ |
| Kích thước exe | – | 215 KiB | 215 KiB | ✅ |

## Đánh giá
- **Độ mượt và mức nhẹ CPU đạt mục tiêu.** Rảnh gần như 0% CPU, cuộn ở tốc độ rất cao mà trung bình vẫn ~119/120 FPS, mỗi frame chỉ tốn ~1.4 ms CPU.
- **RAM ~56 MiB là chi phí nền của D3D11/D2D/DirectComposition + driver GPU**, không phải do dữ liệu. Giảm số hàng vẽ sẵn từ 24 xuống 8 gần như không đổi RAM. Mục tiêu 40 MB là không thực tế với GPU thật. **Đề xuất sửa budget `luna.exe` thành < 70 MiB.** (Để so sánh: app chính của FileSmash đo được ~100 MiB private.)
- **Startup 246–268 ms** chủ yếu do khởi tạo device D3D/D2D và font. Hướng xử lý ở M1: hiện cửa sổ trước rồi khởi tạo GPU, và dùng process launcher thường trú (đã có trong plan) để mở cửa sổ gần như tức thì.
- **~3% frame trễ** khi cuộn cực nhanh: cần điều tra ở M1 (khả năng do `Trim` hoặc nhịp `DwmFlush` khi vẽ vài strip trong một frame). Hướng thử: gom việc vẽ thành một strip mỗi frame, gọi `Trim` thưa hơn, đo bằng PIX/GPUView.

## Chưa làm trong M0 (có chủ đích)
- Title bar tự vẽ (đang dùng title bar hệ thống + Mica). Để sang M1.
- Test tự động cho device lost (code xử lý đã có nhưng chưa giả lập được). Cần test tay: đổi driver hoặc dùng `dxcap -forcetdr`.
- Chưa đo trên màn 144/240 Hz và chưa đo khi đổi DPI giữa hai màn hình (CẦN TEST TAY).

## Cách chạy
```powershell
cd native; $env:TMP='D:\tmp'; cargo run --release -p luna-spike
```
Bench: `target\release\luna-spike.exe --bench D:\tmp\bench.txt`
