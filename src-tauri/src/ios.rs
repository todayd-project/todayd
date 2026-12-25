//! The iPhone's side of the window, as `MainActivity.kt` is Android's: the
//! page kept clear of the notch, the home bar and the keyboard, and the
//! room around it painted in the page's colour. UIKit is called straight
//! from here, so the Xcode project (`gen/apple`) holds no code of ours.

use objc2::{class, msg_send, runtime::AnyObject};

/// `UIScrollViewContentInsetAdjustmentNever`.
const INSETS_NEVER: isize = 2;

/// Pins the page between the safe area's edges and the keyboard's top (the
/// safe area's foot while there is none). The page's window then changes
/// its size with the keyboard, as on Android, which is how the editor sees
/// it (`followWindow`, Editor.tsx). Left to itself the web view lies under
/// the bars and the keyboard and keeps its size.
pub fn fit(webview: &tauri::webview::PlatformWebview) {
    let page: *mut AnyObject = webview.inner().cast();
    // SAFETY: `with_webview` gives the live WKWebView and runs on the main
    // thread, which UIKit asks for. Every selector is public UIKit, of iOS
    // 15 or before, with the types it declares.
    unsafe {
        let around: *mut AnyObject = msg_send![page, superview];
        if around.is_null() {
            eprintln!("todayd: the page has no view around it: it isn't kept clear of the bars");
            return;
        }
        // It is within the safe area already: no insets of its own as well.
        let scroll: *mut AnyObject = msg_send![page, scrollView];
        let _: () = msg_send![scroll, setContentInsetAdjustmentBehavior: INSETS_NEVER];
        let _: () = msg_send![page, setTranslatesAutoresizingMaskIntoConstraints: false];
        let safe: *mut AnyObject = msg_send![around, safeAreaLayoutGuide];
        let keyboard: *mut AnyObject = msg_send![around, keyboardLayoutGuide];

        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![page, topAnchor], msg_send![safe, topAnchor]);
        pin(a, b);
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![page, leadingAnchor], msg_send![safe, leadingAnchor]);
        pin(a, b);
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![page, trailingAnchor], msg_send![safe, trailingAnchor]);
        pin(a, b);
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![page, bottomAnchor], msg_send![keyboard, topAnchor]);
        pin(a, b);
    }
}

/// SAFETY: two live anchors of the same axis, on the main thread.
pub(crate) unsafe fn pin(anchor: *mut AnyObject, to: *mut AnyObject) {
    unsafe {
        let constraint: *mut AnyObject = msg_send![anchor, constraintEqualToAnchor: to];
        let _: () = msg_send![constraint, setActive: true];
    }
}

/// Paints the room around the page, and has the status bar and the keyboard
/// follow the app's theme: `Some(dark)`, or `None` to follow the phone. The
/// style is the window's, so with a theme of the app's own the page's
/// `prefers-color-scheme` says that theme too; `None` gives it back.
pub fn paint(webview: &tauri::webview::PlatformWebview, (r, g, b): (u8, u8, u8), dark: Option<bool>) {
    let page: *mut AnyObject = webview.inner().cast();
    let part = |c: u8| f64::from(c) / 255.0;
    // UIUserInterfaceStyle: unspecified, light, dark.
    let style: isize = dark.map_or(0, |dark| if dark { 2 } else { 1 });
    // SAFETY: as in `fit`; a message to nil does nothing.
    unsafe {
        let color: *mut AnyObject = msg_send![class!(UIColor), colorWithRed: part(r), green: part(g), blue: part(b), alpha: 1.0f64];
        let around: *mut AnyObject = msg_send![page, superview];
        let window: *mut AnyObject = msg_send![page, window];
        let _: () = msg_send![around, setBackgroundColor: color];
        let _: () = msg_send![window, setOverrideUserInterfaceStyle: style];
    }
}
