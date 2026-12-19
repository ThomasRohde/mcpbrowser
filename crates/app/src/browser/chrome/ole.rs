//! Windows OLE bridge. GPUI registers a files-only target on the top-level
//! HWND. Replace that target for Ternlet's chrome only. WebView2 owns the
//! page's drop targets. Never invoke GPUI from a COM callback or borrow the
//! view across DoDragDrop's nested message loop.
use super::drag::{External, Layout};
use crate::omnibox::transfer::{MAX_UNITS, Transfer};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::{
    Foundation::{
        DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, GlobalFree, HWND, POINT,
        POINTL, S_OK,
    },
    Graphics::Gdi::ScreenToClient,
    Storage::FileSystem::GetDriveTypeW,
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL},
        DataExchange::RegisterClipboardFormatW,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{
            CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK,
            DROPEFFECT_NONE, DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget,
            IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
        },
        SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
        WindowsProgramming::DRIVE_FIXED,
    },
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, ReleaseCapture, VK_LBUTTON},
        Shell::{CFSTR_INETURLW, DragQueryFileW, HDROP, SHCreateDataObject},
    },
};
use windows::core::{BOOL, HRESULT, PCWSTR, Ref, Result, implement};

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}

// Query one supported format at a time. Never interpret HTML or virtual
// file streams, and do not fall back to a filename or link caption if the
// source offered a file or a URL that failed validation.
fn read_offer(data: &IDataObject) -> Option<Transfer> {
    let url = unsafe { RegisterClipboardFormatW(CFSTR_INETURLW) } as u16;
    for id in [CF_HDROP.0, url, CF_UNICODETEXT.0] {
        let fmt = format(id);
        if id == 0 || unsafe { data.QueryGetData(&fmt) } != S_OK {
            continue;
        }
        let medium = Medium(unsafe { data.GetData(&fmt) }.ok()?);
        if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
            return None;
        }
        let handle = unsafe { medium.0.u.hGlobal };
        if handle.is_invalid() {
            return None;
        }
        if id == CF_HDROP.0 {
            let drop = HDROP(handle.0);
            let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
            if count != 1 {
                return None;
            }
            let n = unsafe { DragQueryFileW(drop, 0, None) } as usize;
            if !(4..MAX_UNITS).contains(&n) {
                return None;
            }
            let mut buf = vec![0u16; n + 1];
            if unsafe { DragQueryFileW(drop, 0, Some(&mut buf)) } as usize != n {
                return None;
            }
            let name = String::from_utf16(&buf[..n]).ok()?;
            let file = Transfer::from_file(Path::new(&name))?;
            let root = [buf[0], buf[1], buf[2], 0];
            return (unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == DRIVE_FIXED)
                .then_some(file);
        }
        let bytes = unsafe { GlobalSize(handle) };
        if bytes < 2 {
            return None;
        }
        let ptr = unsafe { GlobalLock(handle) } as *const u16;
        if ptr.is_null() {
            return None;
        }
        // HGLOBAL may be padded. Stop at the first UTF-16 terminator,
        // never scanning beyond the allocation or our input budget.
        let text = unsafe {
            let src = std::slice::from_raw_parts(ptr, (bytes / 2).min(MAX_UNITS + 1));
            let value = src
                .iter()
                .position(|v| *v == 0)
                .and_then(|len| String::from_utf16(&src[..len]).ok());
            let _ = GlobalUnlock(handle);
            value
        }?;
        let transfer = Transfer::from_text(&text)?;
        if id == url && !matches!(transfer, Transfer::Web(_)) {
            return None;
        }
        return Some(transfer);
    }
    None
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    layout: Rc<RefCell<Layout>>,
    tx: UnboundedSender<External>,
    data: RefCell<Option<Transfer>>,
}

impl Target {
    fn process(&self, pt: &POINTL, effect: *mut DROPEFFECT, drop: bool) {
        if effect.is_null() {
            return;
        }
        let offered = unsafe { *effect };
        unsafe {
            *effect = DROPEFFECT_NONE;
        }
        let mut point = POINT { x: pt.x, y: pt.y };
        let mut notify = || {
            let data = self.data.borrow();
            let data = data.as_ref()?;
            if !unsafe { ScreenToClient(self.hwnd, &mut point) }.as_bool() {
                return None;
            }
            let layout = self.layout.try_borrow().ok()?;
            let pos = layout.logical(point.x, point.y);
            let zone = layout.target(pos, data)?;
            let operation = if offered.contains(DROPEFFECT_COPY) {
                DROPEFFECT_COPY
            } else if offered.contains(DROPEFFECT_LINK) {
                DROPEFFECT_LINK
            } else {
                return None;
            };
            let event = if drop {
                External::Commit(pos, zone, data.clone())
            } else {
                External::Over(pos, zone)
            };
            self.tx.send(event).ok()?;
            unsafe {
                *effect = operation;
            }
            Some(())
        };
        if notify().is_none() {
            let _ = self.tx.send(External::Leave);
        }
        if drop {
            self.data.replace(None);
        }
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        obj: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.data.replace(obj.as_ref().and_then(read_offer));
        self.process(pt, effect, false);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.process(pt, effect, false);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.data.replace(None);
        let _ = self.tx.send(External::Leave);
        Ok(())
    }
    fn Drop(
        &self,
        _: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Use exactly the immutable, validated payload shown on DragEnter.
        self.process(pt, effect, true);
        Ok(())
    }
}

pub(super) fn register(
    hwnd: HWND,
    layout: Rc<RefCell<Layout>>,
    tx: UnboundedSender<External>,
) -> Result<()> {
    let target: IDropTarget = Target {
        hwnd,
        layout,
        tx,
        data: RefCell::new(None),
    }
    .into();
    unsafe {
        // GPUI revokes the registered target on window destruction.
        let _ = RevokeDragDrop(hwnd);
        RegisterDragDrop(hwnd, &target)
    }
}

#[implement(IDropSource)]
struct Source;

pub(super) fn activate(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
    unsafe {
        if GetForegroundWindow() != hwnd {
            let _ = SetForegroundWindow(hwnd);
        }
        if GetForegroundWindow() == hwnd {
            let _ = SetFocus(Some(hwnd));
        }
    }
}

#[allow(non_snake_case)]
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if !keys.contains(MK_LBUTTON) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

// The shell data object owns the allocations after successful SetData.
fn add_text(data: &IDataObject, id: u16, value: &[u16]) -> Result<()> {
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(value))?;
        let ptr = GlobalLock(block) as *mut u16;
        if ptr.is_null() {
            let err = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(block));
            return Err(err);
        }
        std::ptr::copy_nonoverlapping(value.as_ptr(), ptr, value.len());
        let _ = GlobalUnlock(block);
        let mut medium = Medium(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: block },
            ..Default::default()
        });
        data.SetData(&format(id), &medium.0, true)?;
        medium.0 = STGMEDIUM::default();
    }
    Ok(())
}

pub(super) fn offer(hwnd: HWND, url: &str) -> Result<()> {
    let value: Vec<_> = url.encode_utf16().chain([0]).collect();
    unsafe {
        if GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 {
            return Ok(());
        }
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        add_text(&data, CF_UNICODETEXT.0, &value)?;
        let id = RegisterClipboardFormatW(CFSTR_INETURLW) as u16;
        if id != 0 {
            add_text(&data, id, &value)?;
        }
        let source: IDropSource = Source.into();
        let mut actual = DROPEFFECT_NONE;
        DoDragDrop(
            &data,
            &source,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut actual,
        )
        .ok()
    }
}
