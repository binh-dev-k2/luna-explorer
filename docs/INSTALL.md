# Cài đặt và sử dụng Luna Explorer / Installation Guide

---

## Tiếng Việt

### 1. Tải về
Vào trang **Releases** của kho GitHub và tải `luna-<phiên-bản>.zip`, sau đó **giải nén** toàn bộ vào một thư mục (gồm `luna.exe`, `luna-admin.exe` cho thao tác UAC và `luna-launcher.exe` cho phím tắt nền `Win+Alt+E`).

### 2. Cài đặt (không cần quyền Admin)
- Chạy `luna.exe` từ thư mục vừa giải nén, mở **Cài đặt** (nút bánh răng hoặc `Ctrl+,`) và bấm **Cài đặt** ở dòng *Cài đặt ứng dụng*. Hoặc chạy từ dòng lệnh:
  ```powershell
  .\luna.exe --install
  ```
- Cả 3 tệp (`luna.exe`, `luna-admin.exe`, `luna-launcher.exe`) được chép vào `%LOCALAPPDATA%\Programs\Luna`, kèm shortcut trong menu Start và mục **Luna Explorer** trong **Cài đặt Windows → Ứng dụng**.
- Nếu SmartScreen cảnh báo (bản chưa ký số), chọn **Thông tin khác → Vẫn chạy**.

### 3. Dùng Luna làm trình quản lý tệp mặc định
Trong Cài đặt của Luna, đặt **Trình quản lý tệp mặc định** thành **Bật**. Từ đó thư mục, ổ đĩa và phím **Win+E** sẽ mở bằng Luna. Thiết lập này chỉ ghi vào HKCU (riêng tài khoản của bạn). Nên cài Luna trước để đường dẫn không đổi.

Thùng rác, Control Panel và các thư mục đặc biệt khác vẫn mở bằng Explorer.

### 4. Quay lại File Explorer
Đặt **Trình quản lý tệp mặc định** thành **Tắt**. Gỡ cài đặt Luna cũng tự tắt thiết lập này.

### 5. Cập nhật
Bản đã cài tự kiểm tra bản mới mỗi ngày một lần, và báo trên thanh trạng thái khi có. Bấm **Cập nhật** trong Cài đặt để kiểm tra ngay; bấm lần nữa để tải gói `luna-<phiên-bản>.zip` (hoặc `luna.exe` nếu manifest cũ). Luna kiểm tra SHA-256 trước khi giải nén, tạm dừng `luna-launcher.exe` (nếu đang chạy), hoán đổi đồng bộ cả 3 tệp kèm rollback nếu có lỗi, rồi khởi động lại launcher. Nếu vừa nâng cấp từ v0.1.0 khiến thiếu `luna-admin.exe`/`luna-launcher.exe`, Luna sẽ đề nghị tải gói của đúng phiên bản hiện tại để bổ sung. Khởi động lại Luna để dùng bản mới.

### 6. Gỡ cài đặt
Vào **Cài đặt Windows → Ứng dụng → Luna Explorer → Gỡ cài đặt**, hoặc chạy:
```powershell
& "$env:LOCALAPPDATA\Programs\Luna\luna.exe" --uninstall
```
Luna sẽ dừng `luna-launcher.exe`, gỡ tự khởi động (HKCU `Run`), gỡ đặt làm trình quản lý tệp mặc định (HKCU), xoá shortcut và thư mục `%LOCALAPPDATA%\Programs\Luna`. Cài đặt cá nhân trong `%LOCALAPPDATA%\Luna` (`settings.ini`) được **giữ lại** trừ khi bạn chọn xoá khi được hỏi (hoặc truyền `--purge`).

---

## English

### 1. Download
Get `luna-<version>.zip` from the GitHub **Releases** page and **extract** all files into a folder (`luna.exe`, `luna-admin.exe` for UAC elevation, and `luna-launcher.exe` for the resident `Win+Alt+E` hotkey).

### 2. Install (no admin rights)
- Run `luna.exe` from the extracted folder, open **Settings** (gear button or `Ctrl+,`) and click **Install** on the *Installation* row, or run `luna.exe --install`.
- All three binaries (`luna.exe`, `luna-admin.exe`, `luna-launcher.exe`) are copied to `%LOCALAPPDATA%\Programs\Luna`, a Start-menu shortcut is created, and **Luna Explorer** appears in **Windows Settings → Apps**.
- If SmartScreen warns about an unsigned download, choose **More info → Run anyway**.

### 3. Make Luna the default file manager
In Luna's Settings set **Default file manager** to **On**. Folders, drives and **Win+E** then open in Luna. Only HKCU (your account) is changed. Install Luna first so the registered path stays valid.

Recycle Bin, Control Panel and other special folders keep opening in Explorer.

### 4. Go back to File Explorer
Set **Default file manager** to **Off**. Uninstalling Luna does this as well.

### 5. Updates
Installed copies check once a day and announce a new version in the status bar. **Updates** in Settings checks right away; click it again to download `luna-<version>.zip` (with `luna.exe` fallback for legacy manifests). Luna verifies the SHA-256 checksum before extracting, stops `luna-launcher.exe` if running, swaps all 3 binaries with rollback on failure, and restarts the launcher. If you upgraded from v0.1.0 and `luna-admin.exe` or `luna-launcher.exe` is missing in the install folder, Luna will offer to download the matching release package to add them. Restart Luna to use the new version.

### 6. Uninstall
Use **Windows Settings → Apps → Luna Explorer → Uninstall**, or run `luna.exe --uninstall` from the install folder. Luna stops `luna-launcher.exe`, removes the HKCU `Run` autostart entry, restores File Explorer in HKCU, and removes the shortcut and `%LOCALAPPDATA%\Programs\Luna`. Your settings in `%LOCALAPPDATA%\Luna` (`settings.ini`) are **kept** unless you choose to delete them when prompted (or pass `--purge`).
