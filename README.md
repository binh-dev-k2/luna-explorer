# Luna Explorer

A fast, light file manager for Windows, written in Rust. The UI is drawn by the GPU with
Direct3D 11, DirectComposition and Direct2D/DirectWrite (no WebView). It uses no CPU while
idle and about 60–100 MB of RAM.

## Features
- Tabs, split view, details and grid views with thumbnails, preview pane (images, text,
  video and PDF via shell thumbnails, folder sizes).
- Drag and drop and file operations through the Windows copy engine (undo, conflicts), live
  folders, recursive search, typed paths with suggestions, inline rename.
- Pinned folders, resizable/selectable columns, Luna's own context menu with the full shell
  menu one click away, quick launcher (`Ctrl+K`, `Win+Alt+E`).
- Dark and light themes, English and Vietnamese, per-user install, default file manager
  (Win+E) and self-update.

See [docs/INSTALL.md](docs/INSTALL.md) to install and [docs/PLAN.md](docs/PLAN.md) for the design.

## Build
Requires Windows 10/11 and the stable Rust toolchain (MSVC).

```powershell
cargo build --release -p luna-app   # target\release\luna.exe
cargo test
cargo clippy --all-targets -- -D warnings
```

Run `target\release\luna.exe [folder]`. Set `LUNA_TRACE=1` to write `luna-trace.log`, or
`LUNA_BENCH=<path>` to log startup/first-frame and folder-listing timings for benchmarking.

## Layout
| Path | What |
|------|------|
| `crates/luna-app` | The application: window, views, input, settings |
| `crates/luna-core` | File system, shell, clipboard, drag and drop, thumbnails, install/update |
| `crates/luna-ui` | Window host, painter, palette, text formats, scrolling |
| `crates/luna-render` | D3D11, DirectComposition and Direct2D device setup |
| `crates/luna-spike` | The original rendering spike and benchmark |
| `tools/` | Release (`make-release.ps1`), signing and test-data scripts |

## Release
Push a `v<version>` tag: the workflow tests the code, runs `tools/make-release.ps1` and
attaches `luna.exe`, `luna-<version>.zip` and `latest.json` to a draft GitHub release.
Publishing that release makes installed copies update.
