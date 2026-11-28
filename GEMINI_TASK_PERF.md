# PROMPT CHO GEMINI: Tối ưu hiệu năng khi rảnh (copy toàn bộ phần dưới)

---

Tiếp tục Luna Explorer. Mọi luật trong `GEMINI_PROMPT.md` vẫn áp dụng. Build/test dùng `$env:TMP='D:\tmp'; $env:TEMP='D:\tmp'` và `-j 2` (ổ C gần đầy).

## Vấn đề (đo trên máy thật, Task Manager)
Bản cài đặt `luna-explorer.exe`: **CPU 12.6%, Disk 55.2 MB/s**, RAM 20.4 MB (chỉ process chính, chưa tính các process WebView2). Một file explorer đang **rảnh** không được đọc đĩa 55 MB/s. Nghi vấn (**chưa xác minh, bạn phải đo**):
- Đọc toàn bộ `$MFT` để dựng index (`search/usn.rs`, `mft_io.rs`), được kích hoạt bởi tính size thư mục hoặc tìm kiếm ngay khi mở app.
- Tính size thư mục tự động (`fs/size*.rs`, `sizes.svelte.ts`) quét đệ quy cả cây thư mục.
- Vòng lặp drain USN mỗi 1 giây trên mọi ổ (`run_drive_worker`), watcher resync lặp lại, hoặc size cache ghi đĩa liên tục.

## Mục tiêu (budget bắt buộc, đo trên **bản release**)
| Trạng thái | CPU | Disk | RAM tổng (exe + mọi process WebView2) |
|---|---|---|---|
| Rảnh sau 30 giây kể từ khi mở, đang xem 1 thư mục | < 0.5% | ~0 MB/s | < 150 MB |
| Thu nhỏ cửa sổ | ~0% | 0 | < 100 MB |
| Mở app (cold start đến frame đầu tiên) | – | – | < 400 ms |
| Lần đầu dựng index MFT (chỉ khi người dùng tìm kiếm) | ≤ 1 core | được phép cao, nhưng **IO priority thấp** | +≤ 300 MB |

## Bước 1: ĐO TRƯỚC, chưa sửa gì
1. Thêm `tracing` + `tracing-subscriber` (**hỏi tôi trước khi thêm**) hoặc dùng log có sẵn, ghi ra file `%LOCALAPPDATA%\Luna Explorer\logs\perf.log` **chỉ khi** có biến môi trường `LUNA_PERF_LOG=1`. Ghi span cho: build MFT index (số record, thời gian, số byte đọc), mỗi lần drain USN, mỗi job size thư mục (path, số file, thời gian), watcher resync, ghi size cache.
2. Chạy bản release, mở app vào `C:\Users\<user>`, để yên 2 phút. Gửi tôi:
   - Bảng: thời điểm → hoạt động → byte đọc/ghi → CPU ms.
   - Số liệu Task Manager hoặc `Get-Process`/`Get-Counter` cho **cả** `luna-explorer.exe` và các `msedgewebview2.exe` con (RAM, CPU, IO read/write bytes) ở giây thứ 5, 30, 120.
3. Xác định **nguyên nhân thật** của 55 MB/s và 12.6% CPU. **Dừng lại, gửi kết quả đo + kế hoạch sửa, chờ tôi OK.**

## Bước 2: Sửa (chỉ sau khi tôi OK), các kỹ thuật cần áp dụng nếu đo cho thấy liên quan
**MFT / tìm kiếm**
- **Không** dựng index lúc mở app. Chỉ dựng khi người dùng mở ô tìm kiếm lần đầu, hoặc khi người dùng bật "Tìm kiếm tức thì" trong Settings (mặc định: tắt cho tới khi được dùng lần đầu).
- Thread dựng index chạy ở **background mode**: `SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN)` (giảm cả CPU lẫn IO priority), đọc theo khối lớn, có nhường CPU.
- **Lưu index xuống đĩa** (`%LOCALAPPDATA%\Luna Explorer\index\<volume-serial>.bin` + USN journal ID + cursor). Lần mở sau chỉ đọc file đó rồi áp USN delta, **không** đọc lại `$MFT`. Journal ID đổi hoặc cursor quá cũ thì mới dựng lại. Có version header, file hỏng thì bỏ và dựng lại.
- Drain USN: thay polling 1 giây bằng `FSCTL_READ_USN_JOURNAL` có `Timeout`/`BytesToWaitFor` (chờ theo sự kiện), hoặc ít nhất là poll 5 giây khi cửa sổ đang focus và **dừng hẳn** khi cửa sổ bị ẩn hay thu nhỏ (catch-up khi hiện lại). Chỉ chạy cho ổ **đã có index**.

**Size thư mục**
- Mặc định **không** tự tính size đệ quy. Chỉ tính khi người dùng bật cột Size thư mục / bấm "Tính size", và chỉ cho các thư mục **đang hiển thị trên màn hình**, tối đa 2 job song song, ở background mode.
- Nếu đã có index MFT thì lấy size từ index (không chạm đĩa). Không có index thì dùng cache theo `(path, mtime)`, mỗi lần chỉ quét lại phần đã đổi.
- Size cache: ghi đĩa gộp lại (debounce ≥ 5 giây, và khi thoát app), không ghi mỗi lần cập nhật.

**Watcher / nền**
- Chỉ watch thư mục của **tab đang hiển thị**. Tab ẩn thì hủy watch, khi quay lại thì liệt kê lại nhanh.
- Resync khi tràn buffer: debounce, giới hạn tối đa 1 lần mỗi 2 giây cho cùng một thư mục.
- Mọi timer/interval ở frontend (`setInterval`, polling) phải dừng khi `document.hidden` hoặc khi cửa sổ thu nhỏ.

**WebView2 / RAM**
- Khi cửa sổ thu nhỏ hoặc ẩn: gọi `ICoreWebView2_19::put_MemoryUsageTargetLevel(LOW)` (qua `webview2-com`/`with_webview`), khôi phục `NORMAL` khi hiện lại.
- Thêm `additionalBrowserArgs` để tắt tính năng không dùng (ví dụ `--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection` và các tính năng nền khác). **Liệt kê từng flag + lý do, không được tắt tính năng bảo mật mà không giải thích.** Giữ lại PDF viewer nếu PreviewPane cần.
- Icon/thumbnail cache: giới hạn theo dung lượng (ví dụ 50 MB RAM), LRU, giải phóng khi thu nhỏ.

**Hủy liệt kê & ổ mạng (SMB)**. Hiện đã có generation (`requestId`) và cờ cancel kiểm tra giữa các lần `FindNextFileW`. Còn thiếu:
- Cờ cancel **không** cứu được khi thread đang kẹt **bên trong** `FindFirstFileExW`/`FindNextFileW` chờ server SMB chậm hoặc chết. Khi bắt đầu liệt kê, lưu handle của thread đó (`OpenThread(THREAD_TERMINATE, …)`, vì đây là quyền mà `CancelSynchronousIo` yêu cầu; **cấm** gọi `TerminateThread`). Khi hủy thì gọi **`CancelSynchronousIo(thread)`** để ngắt lệnh IO đang chặn, và đóng handle khi thread xong. Xử lý `ERROR_OPERATION_ABORTED` như "đã hủy", không phải lỗi. Có test với một thư mục giả chậm nếu làm được; nếu không thì ghi "CẦN TEST TAY với share SMB".
- Liệt kê path mạng (UNC `\\server\...` hoặc `DRIVE_REMOTE`) chạy trên **pool thread riêng**, giới hạn số thread đang chờ mỗi server (ví dụ 2). Một server chết không được làm nghẽn việc liệt kê thư mục trên ổ local.
- UI: nếu sau 300 ms chưa có batch đầu tiên thì hiện "Đang kết nối tới \\server…" kèm nút Hủy. Hiện ngay mọi batch đã có, không đợi xong hết. Thư mục mới mở **ngay**, không chờ thread cũ thoát.
- `list_drives`: **không** gọi `GetVolumeInformationW`/`GetDiskFreeSpaceExW` đồng bộ cho ổ `DRIVE_REMOTE` (ổ mạng đã ngắt có thể treo vài giây đến vài chục giây). Trả về tên ổ ngay, còn label/dung lượng lấy riêng ở nền có timeout 2 giây, quá hạn thì hiện "Không kết nối".
- Trên path mạng: tắt thumbnail mặc định, không tính size thư mục tự động, không dùng MFT. Watcher trên SMB có thể không tin cậy, nên thêm nút Làm mới (F5) và tự làm mới khi cửa sổ được focus lại.

**Build**
- Xác nhận bản đo là release (`opt-level=3`, LTO). Bản `tauri dev` (`opt-level=1`) không dùng để đánh giá hiệu năng.

## Bước 3: Chứng minh
- Lặp lại đúng phép đo ở Bước 1 và gửi bảng **trước / sau** cho mọi chỉ số trong bảng mục tiêu. Không đạt chỉ số nào thì ghi ❌ kèm lý do. **Cấm bịa số.**
- Thêm test cho: lưu/đọc index (round-trip, file hỏng, journal ID đổi), debounce size cache, logic dừng/tiếp tục worker khi ẩn/hiện cửa sổ.
- Chạy đủ: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -j 2`, `npm run check`, `npm run test`.
- Commit: `perf: idle cpu/disk budget, lazy mft index, persisted index` rồi **dừng**.

Bắt đầu bằng **Bước 1: chỉ đo và báo cáo, chưa sửa code** (trừ phần thêm log đo đạc).
