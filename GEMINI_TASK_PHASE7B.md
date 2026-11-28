# PROMPT CHO GEMINI: Phase 7 bổ sung (Win+E) + Phase 7b (copy toàn bộ phần dưới)

---

Tiếp tục dự án Luna Explorer. Mọi luật trong `GEMINI_PROMPT.md` vẫn áp dụng đầy đủ. Đọc lại file đó, rồi đọc mục **Phase 7** và **Phase 7b** trong `PLAN.md` trước khi làm.

## Bối cảnh (đã kiểm chứng trên máy thật)
- Phase 7 đã commit: Luna ghi `HKCU\Software\Classes\{Directory,Drive}\shell\open\command`, có backup/restore, uninstall NSIS/MSI có dọn dẹp, chặn bật trong bản debug, single-instance.
- **Vấn đề 1:** Win+E và icon File Explorer trên taskbar vẫn mở Explorer, vì Win+E mở thư mục ảo Home `{52205fd8-5dfb-447d-801a-d0b52f2e83e1}` bằng verb `opennewwindow`, không đi qua `Directory`.
- **Vấn đề 2:** muốn bật mặc định thì người dùng phải gõ lệnh `--enable-default-explorer`. App sẽ được phát hành cho nhiều người dùng phổ thông tự tải về cài, nên điều này không chấp nhận được.
- **Lưu ý:** mục "Triển khai nhiều máy (admin)" trong Phase 7b của PLAN.md (policy HKLM, ADMX, cài im lặng) đã **bị hủy**. Làm theo Phần C bên dưới, không làm theo mục đó.

## Nhiệm vụ: chia 3 phần, làm xong phần nào báo cáo và dừng phần đó

### Phần A: Win+E mở Luna
1. Khi bật mặc định, ghi thêm `HKCU\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command`:
   - `(Default)` = `"<exe>" --home`
   - `DelegateExecute` = `""` (REG_SZ rỗng)
2. Key này phải dùng **đúng cơ chế backup/restore hiện có** (`default_explorer_reg.rs`), thêm một class backup mới. Không viết cơ chế thứ hai. `--cleanup-default-explorer`, tắt trong Settings, `sync_moved_exe` và uninstall NSIS/MSI đều phải xử lý key này.
3. `--home`: mở tab trang Home/This PC qua single-instance. Phase 8a chưa có thì tạm mở danh sách ổ đĩa. Thêm vào `classify_launch_args`, có test.
4. **Cấm** ghi đè class `Folder`. Các path `::{CLSID}`/`shell:` khác vẫn chuyển cho `explorer.exe`. Khi cần mở This PC bằng Explorer thật, dùng `::{20D04FE0-3AEA-1069-A2D8-08002B30309D}`, **không bao giờ** dùng `{52205fd8...}` (sẽ quay lại Luna). Thêm test chứng minh luồng chuyển tiếp không bao giờ tạo ra `{52205fd8...}`.
5. `is_default_explorer` chỉ trả về "Đang bật" khi **cả 3** key (Directory, Drive, CLSID) đều trỏ đúng exe hiện tại.

### Phần B: Cách bật đơn giản cho người dùng (không gõ lệnh)
1. **Installer NSIS**: thêm trang hoặc checkbox "Đặt Luna làm trình duyệt file mặc định", **mặc định không tích**. Nếu tích, ở cuối quá trình cài, chạy `"<exe>" --enable-default-explorer` **dưới quyền user đang đăng nhập** (nếu installer đang chạy admin thì dùng cơ chế chạy không elevated, ví dụ `ShellExecAsUser` plugin hoặc `explorer.exe "<exe>"`; giải thích lựa chọn của bạn). Không được ghi vào HKCU của tài khoản admin.
2. **Banner lần đầu mở app**: nếu chưa là mặc định và chưa từng hỏi, hiện banner "Dùng Luna thay File Explorer?" với [Bật] [Để sau] [Không hỏi lại]. Lưu lựa chọn trong settings. "Để sau" thì hỏi lại sau 7 ngày.
3. **Settings**: hiển thị trạng thái thật: `Đang bật` / `Đã tắt` / `Bị app khác chiếm` / `Đường dẫn exe cũ`. Có nút "Sửa" khi trạng thái sai. Thêm một đoạn giải thích ngắn: những trường hợp vẫn mở Explorer (điều hướng bên trong cửa sổ Explorer, "Show in folder" của trình duyệt/VS Code, hộp thoại Open/Save).
4. Mọi chuỗi UI mới phải có cả `en.ts` và `vi.ts`.

### Phần C: Phát hành cho người dùng phổ thông (mỗi người tự tải về máy mình cài)
Đây **không phải** triển khai hàng loạt trong doanh nghiệp: **không** làm policy HKLM, ADMX, GPO, Intune hay cài im lặng.
1. **Cài không cần quyền admin**: NSIS `installMode: "currentUser"` (vào `%LOCALAPPDATA%`), không hiện UAC. MSI không bắt buộc. Nếu giữ MSI thì cũng là per-user, còn không thì đề xuất bỏ MSI và chỉ phát hành bản NSIS (nêu lý do trong kế hoạch).
2. **WebView2**: `bundle.windows.webviewInstallMode` = `embedBootstrapper`, để máy chưa có WebView2 vẫn cài được. Ghi lại dung lượng bộ cài trước và sau.
3. **Ký số**: cấu hình `signCommand` đọc thông tin từ **biến môi trường** (Azure Trusted Signing hoặc chứng chỉ OV). Không commit chứng chỉ, mật khẩu hay secret. Chưa có chứng chỉ thì build không ký vẫn phải chạy được.
4. **Mỗi tài khoản Windows tự chọn riêng**: trên cùng một máy, user A bật Luna làm mặc định không được ảnh hưởng user B (vì chỉ ghi HKCU). Kiểm tra code không có chỗ nào ghi HKLM.
5. **Gỡ app sạch**: gỡ từ "Settings > Apps" của Windows phải khôi phục registry như trước khi cài, xóa `%LOCALAPPDATA%\Luna Explorer`, và **hỏi** có xóa settings/theme/ngôn ngữ trong `%APPDATA%\luna` không (mặc định giữ lại).
6. `docs/INSTALL.md` (tiếng Việt + tiếng Anh) viết cho người dùng thường: tải, cài, bật làm mặc định, tắt, gỡ, và những trường hợp vẫn mở Explorer. Có ảnh chụp màn hình thì đặt trong `docs/img/`. Kèm mục "SmartScreen cảnh báo thì làm gì" cho bản chưa ký.
7. Workflow GitHub Actions `release.yml`: khi push tag `v*` thì build bản NSIS, ký nếu có secret, rồi đưa lên GitHub Releases dạng draft. **Không tự publish.**
8. **Không** thêm `tauri-plugin-updater` trong lượt này. Chỉ ghi đề xuất vào báo cáo (cách ký bản cập nhật, nơi chứa file `latest.json`), tôi sẽ quyết sau.

## Luật riêng cho lượt này
- **Không chạy lệnh nào ghi vào `HKCU\Software\Classes` thật** trên máy, trừ bước kiểm thử cuối có ghi rõ trong báo cáo. Test tự động chỉ dùng key tạm `HKCU\Software\LunaExplorerTest_*`.
- **Cấm ghi HKLM** ở bất kỳ đâu (app, installer, test).
- Không đổi hành vi hiện có của Directory/Drive nếu không cần. Nếu cần đổi thì nêu trong kế hoạch.
- File ≤ 400 dòng. `default_explorer.rs` đã gần giới hạn, nên tách module (ví dụ `default_explorer_clsid.rs`).

## Quy trình
1. **Đầu tiên, chỉ gửi kế hoạch** cho cả 3 phần: file sẽ tạo/sửa, hàm chính, cách chạy lệnh bật mặc định từ installer, giữ hay bỏ MSI, rủi ro. **Chờ tôi gõ "OK".**
2. Làm Phần A → chạy kiểm tra (fmt, clippy `-D warnings`, `cargo test`, `npm run check`, `npm run test`) → báo cáo theo mẫu trong GEMINI_PROMPT.md → commit `feat: phase 7 win+e handler` → **dừng, chờ tôi**.
3. Phần B → tương tự → commit `feat: phase 7b default explorer UX` → dừng.
4. Phần C → tương tự → build bộ cài → commit `feat: phase 7b public release packaging` → dừng.

## Báo cáo kiểm thử cuối (sau Phần C)
Dán output thật cho từng bước. Bước nào không làm được trong môi trường của bạn thì ghi rõ "CẦN TEST TAY" và giải thích, **không được ghi ✅**:
1. Trước khi cài: `Get-ItemProperty` của 3 key HKCU (Directory, Drive, CLSID).
2. Cài bằng double-click: không hiện UAC, có tích checkbox → 3 key trỏ đúng exe.
3. Win+E và icon taskbar → mở Luna (CẦN TEST TAY nếu chạy trong desktop cô lập).
4. Mở thư mục từ Win+R → Luna. Mở Recycle Bin → Explorer, không lặp.
5. Cài lại, không tích checkbox → banner lần đầu hiện ra → bấm [Bật] → 3 key được ghi.
6. Gỡ từ Settings > Apps → 3 key sạch, giá trị cũ được khôi phục, có hỏi giữ settings.
7. Dung lượng bộ cài có kèm WebView2 bootstrapper.

Bắt đầu bằng bước 1 của Quy trình: **chỉ gửi kế hoạch, chưa viết code.**
