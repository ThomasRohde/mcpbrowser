//! Native WebView2 child windows sit above the GPUI swap chain. Give the
//! page and companion separate, application-owned clipping parents. Removing
//! just the popup's rectangle from each region keeps the rest of the live
//! page visible and lets Windows route clicks inside the popup to GPUI.
use super::PhysicalRect;
use std::cell::Cell;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos,
    ShowWindow, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
};
use windows::core::w;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cutout {
    pub bounds: PhysicalRect,
    pub radius: i32,
}

pub(crate) struct Viewport {
    pub hwnd: HWND,
    layout: Cell<Option<(PhysicalRect, Option<Cutout>)>>,
}

impl Viewport {
    pub fn new(parent: HWND) -> windows::core::Result<Self> {
        // Windows destroys these child windows with the top-level window.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            layout: Cell::new(None),
        })
    }

    pub fn arrange(&self, bounds: Option<PhysicalRect>, popup: Option<Cutout>) {
        let next = bounds
            .filter(|b| b.width > 0 && b.height > 0)
            .map(|b| (b, popup));
        if self.layout.get() == next {
            return;
        }
        let Some((b, _)) = next else {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.layout.set(None);
            return;
        };
        // Same coordinate space as the top-level client, including for
        // off-screen capture. Never resize or recreate a controller for a menu.
        unsafe {
            let right = b.x + b.width;
            let bottom = b.y + b.height;
            let region = CreateRectRgn(b.x, b.y, right, bottom);
            let mut ok = !region.is_invalid();
            if let Some(Cutout { bounds: c, radius }) = popup {
                let hole = CreateRoundRectRgn(
                    c.x,
                    c.y,
                    c.x + c.width + 1,
                    c.y + c.height + 1,
                    radius * 2,
                    radius * 2,
                );
                ok = ok
                    && !hole.is_invalid()
                    && CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF).0 != 0;
                let _ = DeleteObject(hole.into());
            }
            // SetWindowRgn takes ownership of the region only on success.
            if !ok || SetWindowRgn(self.hwnd, Some(region), true) == 0 {
                let _ = DeleteObject(region.into());
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                self.layout.set(None);
                tracing::warn!("Failed to clip the browser viewport");
                return;
            }
            if SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                right,
                bottom,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
            )
            .is_ok()
            {
                self.layout.set(next);
            }
        }
    }
}
