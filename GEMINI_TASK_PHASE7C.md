# PROMPT CHO GEMINI: Sửa Phần C của Phase 7b (copy toàn bộ phần dưới)

---

Tiếp tục Luna Explorer. Mọi luật trong `GEMINI_PROMPT.md` vẫn áp dụng. Phần A (Win+E) và Phần B (UX bật mặc định) đã được review và **giữ nguyên, không sửa**.

## Vấn đề
Commit `e0e17f9 feat: phase 7b silent deploy and policy` làm **sai yêu cầu**. App này phát hành cho **người dùng phổ thông tự tải về cài**, không phải doanh nghiệp cài hàng loạt. Policy HKLM, ADMX, GPO, Intune và cài im lặng `/DEFAULTEXPLORER` **đã bị hủy**. `PLAN.md` mục Phase 7b đã được cập nhật, đọc lại trước khi làm.

## Môi trường máy (bắt buộc)
Ổ C gần đầy (< 1GB trống). Mọi lệnh build/test phải đặt thư mục tạm sang ổ D và giới hạn số luồng, nếu không sẽ gặp lỗi giả kiểu `can't find crate` hoặc `rlib format`:
```powershell
$env:TMP='D:\tmp'; $env:TEMP='D:\tmp'; cargo test -j 2
```
Nếu vẫn gặp lỗi đó thì báo lại, **không** sửa code để né lỗi.

## Việc 1: Gỡ bỏ hoàn toàn phần policy/cài hàng loạt
- Xóa `src-tauri/src/shell/default_explorer_policy.rs` và mọi chỗ gọi tới nó (commands, lib.rs, frontend, i18n, test). Bỏ trạng thái "Bị quản trị viên khóa" trong UI.
- `src-tauri/windows/hooks.nsh`: xóa mọi `WriteRegDWORD/ReadRegDWORD/DeleteRegValue/DeleteRegKey HKLM`, `LUNA_POLICY_KEY`, tham số `/DEFAULTEXPLORER`. **Giữ** checkbox bật mặc định chạy qua `nsis_tauri_utils::RunAsUser` và hook gỡ `--cleanup-default-explorer`.
- `uninstall.wxs` và mọi file ADMX/ADML (nếu có): gỡ phần policy.
- Xóa `docs/DEPLOY.md`.
- **Kiểm tra:** chạy `rg -n "HKEY_LOCAL_MACHINE|HKLM|DEFAULTEXPLORER|Policies\\\\LunaExplorer" src src-tauri docs` và dán output. Không được còn chỗ nào **ghi** HKLM. Nếu còn chỗ **đọc** thì phải giải thích vì sao.

## Việc 2: Cài không cần admin
- `tauri.conf.json` → `bundle.windows.nsis.installMode: "currentUser"`. Cài vào `%LOCALAPPDATA%\Luna Explorer`, không hiện UAC.
- **MSI:** đề xuất **bỏ** target `msi`, chỉ phát hành NSIS, vì MSI của Tauri là per-machine nên cần admin. Nếu bạn thấy nên giữ thì nêu lý do trong kế hoạch, chờ tôi quyết. Nếu bỏ MSI thì xóa luôn `uninstall.wxs` và cấu hình `wix`.

## Việc 3: Gỡ app sạch, hỏi giữ dữ liệu
- Khi gỡ (từ Settings > Apps hoặc `uninstall.exe`): khôi phục registry HKCU (đã có), xóa thư mục cài.
- Hỏi bằng hộp thoại NSIS: "Xóa cả cài đặt, theme và ngôn ngữ của bạn (`%APPDATA%\luna`)?" **mặc định là Không (giữ lại)**. Khi gỡ im lặng `/S` thì luôn giữ.
- **Không** hỏi khi đang cập nhật (`$UpdateMode = 1`).

## Việc 4: `scripts/sign.ps1` an toàn hơn
- Bỏ `Invoke-Expression`. Nếu cần cho phép lệnh ký tùy biến thì nhận qua 2 biến riêng `LUNA_SIGN_EXE` và `LUNA_SIGN_ARGS` (mảng JSON), rồi gọi `& $exe @args $FilePath`. Đường dẫn file luôn là **một argument riêng**, không ghép vào chuỗi lệnh.
- Không có biến môi trường ký số thì bỏ qua bước ký như hiện tại.

## Việc 5: Tài liệu & phát hành
- `docs/INSTALL.md` (tiếng Việt trước, tiếng Anh sau), viết cho người dùng **không biết lập trình**: tải ở đâu, cài, bật làm mặc định (checkbox / banner / Settings), tắt, gỡ, những trường hợp vẫn mở Explorer, và "SmartScreen cảnh báo 'Windows protected your PC' thì bấm More info → Run anyway" cho bản chưa ký. **Không** có lệnh PowerShell trong phần dành cho người dùng thường.
- `.github/workflows/release.yml`: trigger khi push tag `v*`, chạy `windows-latest`, cài Node + Rust, `npm ci`, `npm run tauri build`, ký nếu có secret (`LUNA_SIGN_*` lấy từ GitHub Secrets), rồi upload file `*-setup.exe` lên **draft** GitHub Release. **Không tự publish**, không hardcode secret. Thêm job chạy `cargo clippy -D warnings`, `cargo test`, `npm run check`, `npm run test` trước khi build; job này fail thì không build.
- **Không** thêm `tauri-plugin-updater`. Chỉ viết đề xuất trong báo cáo.

## Quy trình
1. **Chỉ gửi kế hoạch trước**: danh sách file xóa/sửa/tạo, quyết định MSI, cách làm hộp thoại hỏi giữ dữ liệu. Chờ tôi gõ "OK".
2. Làm xong cả 5 việc → chạy (với `TMP=D:\tmp`, `-j 2`):
   `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -j 2`, `npm run check`, `npm run test`, `npm run tauri build -- --no-sign`. Dán **output thật**.
3. Dán output lệnh `rg` ở Việc 1.
4. Kiểm thử bằng bộ cài vừa build, báo cáo từng bước. Bước nào không tự làm được thì ghi "CẦN TEST TAY", **không ghi ✅**:
   - Cài bằng double-click: có hiện UAC không? Thư mục cài ở đâu?
   - Tích checkbox → `Get-ItemProperty` 3 key HKCU (Directory, Drive, CLSID `{52205fd8...}`) trỏ đúng exe.
   - Gỡ, chọn "Không" → 3 key sạch, `%APPDATA%\luna` vẫn còn.
   - Cài lại, gỡ, chọn "Có" → `%APPDATA%\luna` bị xóa.
   - Dung lượng file `-setup.exe`.
5. Commit: `refactor: drop hklm policy, per-user install and release workflow`, rồi **dừng**.

Bắt đầu bằng bước 1: **chỉ gửi kế hoạch, chưa viết code.**
