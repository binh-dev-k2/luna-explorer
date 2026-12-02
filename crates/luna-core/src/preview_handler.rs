//! Windows preview handlers (`IPreviewHandler`): the same Word/Excel/PDF/HTML previews
//! Explorer shows. Handlers are created out of process (`CLSCTX_LOCAL_SERVER`, usually the
//! system's `prevhost.exe`), so their code never runs inside Luna.

use crate::path::to_wide_z;
use crate::CoreError;
use windows::core::{implement, IUnknown, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT, S_FALSE};
use windows::Win32::System::Com::{
    CLSIDFromString, CoCreateInstance, CLSCTX_LOCAL_SERVER, STGM_READ,
};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CLASSES_ROOT, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::{
    IInitializeWithItem, IPreviewHandler, IPreviewHandlerFrame, IPreviewHandlerFrame_Impl,
    IShellItem, SHCreateItemFromParsingName, SHCreateStreamOnFileEx, PREVIEWHANDLERFRAMEINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateAcceleratorTableW, PostMessageW, ACCEL, FVIRTKEY, MSG, WM_KEYDOWN,
};

/// The shell extension slot that names a type's preview handler.
const SLOT: &str = "{8895b1c6-b41f-4c1c-a562-0d564250836f}";

fn read_default(key: &str) -> Option<String> {
    let wkey = to_wide_z(key);
    let mut buf = vec![0u16; 260];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: Read-only query into a local buffer of the declared byte size.
    let r = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            PCWSTR(wkey.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    let s = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
    (!s.is_empty()).then_some(s)
}

/// CLSID string of the preview handler registered for `.ext`, if any.
pub fn handler_for(ext: &str) -> Option<String> {
    if ext.is_empty() || ext.contains(['\\', '/']) {
        return None;
    }
    let dot = format!(".{ext}");
    let direct = [
        format!(r"{dot}\ShellEx\{SLOT}"),
        format!(r"SystemFileAssociations\{dot}\ShellEx\{SLOT}"),
    ];
    direct.iter().find_map(|k| read_default(k)).or_else(|| {
        let progid = read_default(&dot)?;
        read_default(&format!(r"{progid}\ShellEx\{SLOT}"))
    })
}

fn win(e: &windows::core::Error, what: &str) -> CoreError {
    CoreError::Win32 {
        code: e.code().0 as u32,
        path: what.to_owned(),
    }
}

/// Frame site handed to an out-of-process preview handler so navigation keys reach Luna.
#[implement(IPreviewHandlerFrame)]
struct Frame {
    hwnd: HWND,
}

fn is_preview_nav_key(vk: u16) -> bool {
    vk == VK_ESCAPE.0
        || vk == VK_SPACE.0
        || vk == VK_LEFT.0
        || vk == VK_RIGHT.0
        || vk == VK_UP.0
        || vk == VK_DOWN.0
}

impl IPreviewHandlerFrame_Impl for Frame_Impl {
    fn GetWindowContext(&self) -> windows::core::Result<PREVIEWHANDLERFRAMEINFO> {
        let accels = [
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_ESCAPE.0,
                cmd: 1,
            },
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_SPACE.0,
                cmd: 2,
            },
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_LEFT.0,
                cmd: 3,
            },
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_RIGHT.0,
                cmd: 4,
            },
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_UP.0,
                cmd: 5,
            },
            ACCEL {
                fVirt: FVIRTKEY,
                key: VK_DOWN.0,
                cmd: 6,
            },
        ];
        // SAFETY: Valid slice of ACCEL entries; the caller frees the returned HACCEL.
        let haccel = unsafe { CreateAcceleratorTableW(&accels)? };
        Ok(PREVIEWHANDLERFRAMEINFO {
            haccel,
            cAccelEntries: accels.len() as u32,
        })
    }

    fn TranslateAccelerator(&self, pmsg: *const MSG) -> windows::core::Result<()> {
        if pmsg.is_null() {
            return Err(windows::core::Error::from(S_FALSE));
        }
        // SAFETY: COM caller provides a valid pointer to MSG for the duration of this call.
        let msg = unsafe { *pmsg };
        if msg.message == WM_KEYDOWN && is_preview_nav_key(msg.wParam.0 as u16) {
            // SAFETY: Posting keystroke to our own Quick Preview window on the same UI thread.
            let _ = unsafe { PostMessageW(Some(self.hwnd), WM_KEYDOWN, msg.wParam, msg.lParam) };
            return Ok(());
        }
        Err(windows::core::Error::from(S_FALSE))
    }
}

/// A live preview drawn by the handler into a child area of `parent`.
pub struct Previewer {
    handler: IPreviewHandler,
    /// Keeps the `IPreviewHandlerFrame` COM object alive while the out-of-proc handler holds it.
    _site: Option<IUnknown>,
}

impl Previewer {
    /// Starts the handler for `path` (whose extension is `ext`) inside `rect` of `parent`.
    /// Requires COM on the calling (UI) thread.
    pub fn open(path: &str, ext: &str, parent: HWND, rect: RECT) -> Result<Self, CoreError> {
        let clsid_s = handler_for(ext).ok_or_else(|| CoreError::NotFound(ext.to_owned()))?;
        let wclsid = to_wide_z(&clsid_s);
        // SAFETY: Parsing a NUL-terminated CLSID string, then creating the handler out of
        // process; every interface is used on this thread.
        unsafe {
            let clsid: GUID = CLSIDFromString(PCWSTR(wclsid.as_ptr())).map_err(|e| win(&e, ext))?;
            let handler: IPreviewHandler =
                CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER).map_err(|e| win(&e, ext))?;
            let wpath = to_wide_z(path);
            if let Ok(init) = handler.cast::<IInitializeWithFile>() {
                init.Initialize(PCWSTR(wpath.as_ptr()), STGM_READ.0)
                    .map_err(|e| win(&e, path))?;
            } else if let Ok(init) = handler.cast::<IInitializeWithStream>() {
                let stream =
                    SHCreateStreamOnFileEx(PCWSTR(wpath.as_ptr()), STGM_READ.0, 0, false, None)
                        .map_err(|e| win(&e, path))?;
                init.Initialize(&stream, STGM_READ.0)
                    .map_err(|e| win(&e, path))?;
            } else {
                let init: IInitializeWithItem = handler.cast().map_err(|e| win(&e, path))?;
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wpath.as_ptr()), None)
                    .map_err(|e| win(&e, path))?;
                init.Initialize(&item, STGM_READ.0)
                    .map_err(|e| win(&e, path))?;
            }
            let site = handler.cast::<IObjectWithSite>().ok();
            let mut held_site = None;
            if let Some(s) = &site {
                let frame = windows_core::ComObject::new(Frame { hwnd: parent });
                let unk: IUnknown = frame.to_interface();
                if s.SetSite(&unk).is_ok() {
                    held_site = Some(unk);
                }
            }
            if let Err(e) = handler.SetWindow(parent, &raw const rect) {
                if let Some(s) = &site {
                    let _ = s.SetSite(None);
                }
                return Err(win(&e, path));
            }
            if let Err(e) = handler.DoPreview() {
                let _ = handler.Unload();
                if let Some(s) = &site {
                    let _ = s.SetSite(None);
                }
                return Err(win(&e, path));
            }
            Ok(Self {
                handler,
                _site: held_site,
            })
        }
    }

    pub fn raw_handler(&self) -> IPreviewHandler {
        self.handler.clone()
    }

    pub fn resize_handler(handler: &IPreviewHandler, rect: RECT) {
        // SAFETY: Repositioning the handler's area inside its parent.
        let _ = unsafe { handler.SetRect(&raw const rect) };
    }
}

impl Drop for Previewer {
    fn drop(&mut self) {
        // SAFETY: Tells the handler to release the file and its window, then detaches site.
        unsafe {
            let _ = self.handler.Unload();
            if let Ok(site) = self.handler.cast::<IObjectWithSite>() {
                let _ = site.SetSite(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::handler_for;

    #[test]
    fn handler_lookup_is_safe_for_odd_input() {
        assert_eq!(handler_for(""), None);
        assert_eq!(handler_for(r"..\x"), None);
        assert_eq!(handler_for("no-such-extension-luna"), None);
        // Most Windows installs have an HTML previewer; when present it is a CLSID string.
        if let Some(c) = handler_for("html") {
            assert!(c.starts_with('{') && c.ends_with('}'));
        }
    }
}
