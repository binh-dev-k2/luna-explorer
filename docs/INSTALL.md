# Cài đặt và sử dụng Luna Explorer / Installation Guide

---

## Tiếng Việt

### 1. Tải về
Vào trang **Releases** của kho GitHub và tải `luna.exe`. Đó là toàn bộ ứng dụng, đồng thời cũng là trình cài đặt.

### 2. Cài đặt (không cần quyền Admin)
- Chạy `luna.exe`, mở **Cài đặt** (nút bánh răng hoặc `Ctrl+,`) và bấm **Cài đặt** ở dòng *Cài đặt ứng dụng*. Hoặc chạy từ dòng lệnh:
  ```powershell
  .\luna.exe --install
  ```
- Luna được chép vào `%LOCALAPPDATA%\Programs\Luna` và có shortcut trong menu Start. Ứng dụng cũng xuất hiện trong **Cài đặt Windows → Ứng dụng**.
- Nếu SmartScreen cảnh báo (bản chưa ký số), chọn **Thông tin khác → Vẫn chạy**.

### 3. Dùng Luna làm trình quản lý tệp mặc định
Trong Cài đặt của Luna, đặt **Trình quản lý tệp mặc định** thành **Bật**. Từ đó thư mục, ổ đĩa và phím **Win+E** sẽ mở bằng Luna. Thiết lập này chỉ ghi vào HKCU (riêng tài khoản của bạn). Nên cài Luna trước để đường dẫn không đổi.

Thùng rác, Control Panel và các thư mục đặc biệt khác vẫn mở bằng Explorer.

### 4. Quay lại File Explorer
Đặt **Trình quản lý tệp mặc định** thành **Tắt**. Gỡ cài đặt Luna cũng tự tắt thiết lập này.

### 5. Cập nhật
Bản đã cài tự kiểm tra bản mới mỗi ngày một lần, và báo trên thanh trạng thái khi có. Bấm **Cập nhật** trong Cài đặt để kiểm tra ngay. Bấm lần nữa để tải bản mới về; Luna kiểm tra SHA-256 trước khi thay file. Khởi động lại Luna để dùng bản mới.

### 6. Gỡ cài đặt
Vào **Cài đặt Windows → Ứng dụng → Luna Explorer → Gỡ cài đặt**, hoặc chạy:
```powershell
& "$env:LOCALAPPDATA\Programs\Luna\luna.exe" --uninstall
```
Cài đặt cá nhân trong `%LOCALAPPDATA%\Luna` được giữ lại. Muốn xoá hẳn thì xoá thư mục đó.

---

## English

### 1. Download
Get `luna.exe` from the GitHub **Releases** page. It is the whole app and its own installer.

### 2. Install (no admin rights)
- Run `luna.exe`, open **Settings** (gear button or `Ctrl+,`) and click **Install** on the *Installation* row, or run `luna.exe --install`.
- Luna is copied to `%LOCALAPPDATA%\Programs\Luna`, gets a Start-menu shortcut and appears in **Windows Settings → Apps**.
- If SmartScreen warns about an unsigned download, choose **More info → Run anyway**.

### 3. Make Luna the default file manager
In Luna's Settings set **Default file manager** to **On**. Folders, drives and **Win+E** then open in Luna. Only HKCU (your account) is changed. Install Luna first so the registered path stays valid.

Recycle Bin, Control Panel and other special folders keep opening in Explorer.

### 4. Go back to File Explorer
Set **Default file manager** to **Off**. Uninstalling Luna does this as well.

### 5. Updates
Installed copies check once a day and announce a new version in the status bar. **Updates** in Settings checks right away. Click it again to download; Luna verifies the SHA-256 before swapping the exe. Restart Luna to use the new version.

### 6. Uninstall
Use **Windows Settings → Apps → Luna Explorer → Uninstall**, or run `luna.exe --uninstall` from the install folder. Your settings in `%LOCALAPPDATA%\Luna` are kept; delete that folder to remove them too.
