use gpui_kit::*;
use webview_host::{PhysicalRect, WebViewHost};

/// Custom GPUI layout element that synchronizes the active Windows WebView2
/// child HWND's physical pixel bounds with GPUI's computed layout rectangle.
pub struct WebViewViewport {
    host: Option<WebViewHost>,
    companion: bool,
}

impl WebViewViewport {
    pub fn new(host: Option<WebViewHost>) -> Self {
        Self { host, companion: false }
    }

    pub fn companion(host: Option<WebViewHost>) -> Self {
        Self { host, companion: true }
    }
}

impl Element for WebViewViewport {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        if let Some(host) = &self.host {
            let scale = window.scale_factor();
            let rect = PhysicalRect {
                x: (f32::from(bounds.origin.x) * scale).round() as i32,
                y: (f32::from(bounds.origin.y) * scale).round() as i32,
                width: (f32::from(bounds.size.width) * scale).round().max(0.0) as i32,
                height: (f32::from(bounds.size.height) * scale).round().max(0.0) as i32,
            };
            if self.companion {
                host.set_companion_bounds(Some(rect));
            } else {
                host.set_bounds(rect);
            }
        }
    }
}
