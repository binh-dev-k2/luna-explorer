# Hướng dẫn cài đặt và sử dụng Luna Explorer / Installation Guide

---

## Tiếng Việt

### 1. Tải về ở đâu
- Vào trang **Releases** trên kho GitHub của Luna Explorer và tải tệp cài đặt dành cho Windows (`Luna Explorer_<phiên-bản>_x64-setup.exe`).

### 2. Cài đặt (không cần quyền Quản trị / Admin)
1. Nhấp đúp chuột vào tệp `*-setup.exe` vừa tải.
2. Nếu Windows SmartScreen hiện cảnh báo **"Windows protected your PC"** (do bản tải về chưa ký số thương mại), bấm **More info** (Thông tin khác) → **Run anyway** (Vẫn chạy).
3. Trình cài đặt chạy trực tiếp cho tài khoản Windows của bạn và cài vào `%LOCALAPPDATA%\Luna Explorer` mà **không hiện hộp thoại UAC đòi mật khẩu Admin**.

### 3. Bật Luna làm trình duyệt tệp mặc định
Bạn có thể bật (hoặc bỏ qua) theo 3 cách đơn giản mà không cần gõ lệnh:
- **Ngay khi cài**: Ở màn hình chào mừng của bộ cài, tích vào ô **"Đặt Luna làm trình duyệt file mặc định"** (mặc định ô này không tích).
- **Lần đầu mở app**: Nếu Luna chưa là mặc định, một thanh gợi ý phía trên sẽ hỏi *"Dùng Luna thay File Explorer?"* với 3 lựa chọn: **Bật**, **Để sau** (nhắc lại sau 7 ngày), hoặc **Không hỏi lại**.
- **Trong phần Tùy chỉnh cột / Cài đặt** (nút tùy chỉnh cột ở góc phải thanh công cụ):
  - Hiển thị trạng thái thực tế: **Đang bật**, **Đã tắt**, **Bị app khác chiếm**, hoặc **Đường dẫn exe cũ**.
  - Nếu bị ứng dụng khác ghi đè hoặc bạn mới di chuyển thư mục ứng dụng, bấm nút **Sửa** để cập nhật lại.

### 4. Tắt / quay lại Windows File Explorer
- Mở mục **Tích hợp Windows** trong bảng tùy chỉnh ở thanh công cụ và bấm **Hoàn tác về Explorer mặc định**. Luna sẽ khôi phục toàn bộ giá trị trước đó của Windows cho tài khoản của bạn.

### 5. Những trường hợp Windows vẫn mở File Explorer cũ
Để giữ hệ thống ổn định, Luna chỉ thay thế hành vi mở thư mục, ổ đĩa và phím tắt **Win+E** / biểu tượng File Explorer trên thanh tác vụ (riêng cho tài khoản của bạn). Các thao tác sau vẫn mở Windows File Explorer:
- Nhấp vào thư mục hoặc ổ đĩa **bên trong một cửa sổ File Explorer đang mở sẵn**.
- Lệnh **"Show in folder" / "Hiển thị trong thư mục"** từ trình duyệt web, VS Code, hoặc ứng dụng bên thứ ba khác.
- Các hộp thoại **Open / Save** của Windows bên trong từng phần mềm.

### 6. Gỡ cài đặt & giữ hay xóa dữ liệu cá nhân
1. Mở **Windows Settings → Apps → Installed apps**, tìm **Luna Explorer** và chọn **Uninstall** (hoặc chạy `uninstall.exe` trong thư mục cài).
2. Quá trình gỡ sẽ tự động khôi phục đăng ký File Explorer của tài khoản bạn và xóa thư mục ứng dụng.
3. Gần cuối quá trình gỡ, một hộp thoại sẽ hỏi: *"Xóa cả cài đặt, theme và ngôn ngữ của bạn (`%APPDATA%\luna`)?"* (mặc định là **Không**, giữ lại cấu hình của bạn phòng khi cài lại sau này; chỉ xóa nếu bạn bấm **Có**).

---

## English

### 1. Where to download
- Visit the **Releases** page of the Luna Explorer GitHub repository and download the Windows installer (`Luna Explorer_<version>_x64-setup.exe`).

### 2. Installation (No Administrator rights required)
1. Double-click the downloaded `*-setup.exe` file.
2. If Windows SmartScreen displays **"Windows protected your PC"** on an unsigned build, click **More info** → **Run anyway**.
3. Luna Explorer installs under your personal account in `%LOCALAPPDATA%\Luna Explorer` without triggering an Admin/UAC elevation prompt.

### 3. Setting Luna as your default File Explorer
You can enable this without typing any commands in three ways:
- **During setup**: On the installer welcome page, check **"Đặt Luna làm trình duyệt file mặc định"** (unchecked by default).
- **On first launch**: If Luna is not yet your default, a top banner asks *"Use Luna instead of File Explorer?"* with **Enable**, **Later** (asks again after 7 days), and **Don't ask again**.
- **In Settings** (column/settings menu on the toolbar):
  - Displays the live registration state: **Enabled**, **Disabled**, **Taken over by another app**, or **Outdated executable path**.
  - Click **Repair** if another app replaced the handler or the app folder moved.

### 4. Turning off / Restoring Windows File Explorer
- Open the **Windows Integration** section in the toolbar menu and click **Restore Windows Explorer**. Your previous Windows associations are restored automatically.

### 5. Cases that still open Windows File Explorer
Luna replaces directory opening, drive opening, and **Win+E** / taskbar File Explorer launches for your Windows user account. Windows will still open the built-in File Explorer when:
- Navigating folders **inside an already-open Windows File Explorer window**.
- Choosing **"Show in folder"** from web browsers, VS Code, or other third-party apps.
- Opening standard system **Open / Save file dialogs** inside other applications.

### 6. Uninstalling & Keeping or Removing Your Data
1. Open **Windows Settings → Apps → Installed apps**, select **Luna Explorer**, and click **Uninstall** (or run `uninstall.exe`).
2. Your Windows Explorer associations are restored and the program folder is removed automatically.
3. Before finishing, the uninstaller asks whether to remove your settings, themes, and language files (`%APPDATA%\luna`). **No** is selected by default so your preferences stay safe unless you explicitly choose **Yes**.
