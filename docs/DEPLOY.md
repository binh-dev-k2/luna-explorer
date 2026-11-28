# Luna Explorer — Enterprise Deployment Guide

## 1. Silent Installation

### NSIS (`*-setup.exe`)
- Standard per-user silent install (keeps Windows Explorer unchanged):
  ```powershell
  .\Luna Explorer_0.1.0_x64-setup.exe /S
  ```
- Silent install and force Luna Explorer as default (`DefaultExplorer = 1`):
  ```powershell
  .\Luna Explorer_0.1.0_x64-setup.exe /S /DEFAULTEXPLORER=1
  ```
- Silent install and explicitly forbid setting Luna as default (`DefaultExplorer = 0`):
  ```powershell
  .\Luna Explorer_0.1.0_x64-setup.exe /S /DEFAULTEXPLORER=0
  ```

### MSI (`*.msi`) — Intune / GPO / SCCM
`msiexec` supports `ALLUSERS=1` (per-machine into `Program Files`) and `DEFAULTEXPLORER`:

- Force enable default explorer policy + silent per-machine install:
  ```powershell
  msiexec /i "Luna Explorer_0.1.0_x64_en-US.msi" /qn ALLUSERS=1 DEFAULTEXPLORER=1
  ```
- Forbid default explorer policy + silent per-machine install:
  ```powershell
  msiexec /i "Luna Explorer_0.1.0_x64_en-US.msi" /qn ALLUSERS=1 DEFAULTEXPLORER=0
  ```
- Install silently leaving choice to each user (no HKLM policy written):
  ```powershell
  msiexec /i "Luna Explorer_0.1.0_x64_en-US.msi" /qn ALLUSERS=1
  ```

## 2. Group Policy (ADMX / ADML) & Registry Policy

Policy path: `HKLM\Software\Policies\LunaExplorer`, `REG_DWORD` value `DefaultExplorer`:
- `1` — Force enabled: on app startup for any Windows account, if HKCU handlers are not active yet, Luna backs up existing HKCU values and registers `Directory`, `Drive`, and `Win+E` Home CLSID automatically. Settings toggle and prompt banner are locked.
- `0` — Force disabled: on app startup, removes/restores any active Luna HKCU handlers, hides the Settings toggle, and suppresses the prompt banner.
- Absent — User decides via the NSIS checkbox, first-run banner, or Settings panel.

GPO template files in this repository:
- `deploy/luna-policy.admx` -> copy to `%SystemRoot%\PolicyDefinitions\luna-policy.admx`
- `deploy/en-US/luna-policy.adml` -> copy to `%SystemRoot%\PolicyDefinitions\en-US\luna-policy.adml`
- `deploy/vi-VN/luna-policy.adml` -> copy to `%SystemRoot%\PolicyDefinitions\vi-VN\luna-policy.adml`

Then configure **Computer Configuration > Administrative Templates > Luna Explorer > Set Luna Explorer as Default File Explorer**.

### GPO Preservation Rule (`InstalledByLuna=1`)
The Luna Explorer application never writes to `HKLM`. Only the NSIS/MSI installers write `DefaultExplorer` when `/DEFAULTEXPLORER=` or `DEFAULTEXPLORER=` is explicitly passed, and also record `InstalledByLuna = 1`.
- If `DefaultExplorer` already existed without `InstalledByLuna = 1` (managed by GPO/Intune), the installer neither overwrites it nor removes it on uninstall.
- On uninstall, the installer deletes `DefaultExplorer` and `InstalledByLuna` **only if `InstalledByLuna = 1`**.

## 3. Intune Win32 App Packaging
- Package `Luna Explorer_0.1.0_x64_en-US.msi` (or wrap NSIS via `IntuneWinAppUtil`).
- Detection rule: Registry `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall` product code or binary at `%ProgramFiles%\Luna Explorer\luna-explorer.exe`.
- Install command: `msiexec /i "Luna Explorer_0.1.0_x64_en-US.msi" /qn ALLUSERS=1 DEFAULTEXPLORER=1`
- Uninstall command: `msiexec /x {PRODUCT-CODE} /qn`

## 4. Single-Machine Verification
Run in PowerShell to inspect all three HKCU shell keys plus the machine policy key:

```powershell
Get-ItemProperty -Path 'HKCU:\Software\Classes\Directory\shell\open\command' -ErrorAction SilentlyContinue
Get-ItemProperty -Path 'HKCU:\Software\Classes\Drive\shell\open\command' -ErrorAction SilentlyContinue
Get-ItemProperty -Path 'HKCU:\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command' -ErrorAction SilentlyContinue
Get-ItemProperty -Path 'HKLM:\Software\Policies\LunaExplorer' -ErrorAction SilentlyContinue
```

Expected when active for the signed-in user:
- `Directory` & `Drive` `(Default)` = `"<path>\luna-explorer.exe" "%1"`, `DelegateExecute` = `""`, and parent `shell` `(Default)` = `"open"`.
- Win+E Home CLSID `(Default)` = `"<path>\luna-explorer.exe" --home`, `DelegateExecute` = `""`.

## 5. Bulk Uninstall
- **MSI**:
  ```powershell
  $apps = Get-ChildItem 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall' |
    Get-ItemProperty | Where-Object { $_.DisplayName -eq 'Luna Explorer' }
  foreach ($a in $apps) { Start-Process msiexec.exe -ArgumentList "/x $($a.PSChildName) /qn" -Wait }
  ```
- **NSIS** (per-user or per-machine):
  ```powershell
  & "$env:LOCALAPPDATA\Luna Explorer\uninstall.exe" /S
  ```
Both uninstallers run `"luna-explorer.exe" --cleanup-default-explorer` (restoring HKCU backups) and clean `HKLM\Software\Policies\LunaExplorer` only when `InstalledByLuna = 1`.

## 6. Code Signing & WebView2 Bootstrapper
- `bundle.windows.webviewInstallMode` is set to `embedBootstrapper` so clean Windows machines without WebView2 Runtime can still bootstrap offline/online automatically.
- `bundle.windows.signCommand` executes [`scripts/sign.ps1`](../scripts/sign.ps1) reading credentials strictly from environment variables (never committed to git):
  - `LUNA_SIGN_THUMBPRINT`: SHA-1 thumbprint in Windows Cert Store
  - or `LUNA_SIGN_PFX` (+ `LUNA_SIGN_PASSWORD`): path to PFX certificate
  - or `LUNA_SIGN_CMD`: full custom command template with `%1` (for Azure Trusted Signing / HSM)
  - `LUNA_SIGN_TIMESTAMP_URL` (optional, defaults to `http://timestamp.digicert.com`)
- If no signing environment variable is set, `scripts/sign.ps1` logs a skip notice and exits `0`, so unsigned local builds (`npm run tauri build`) continue to succeed without `--no-sign`.
