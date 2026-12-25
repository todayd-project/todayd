//! The iPhone's side of the window, as `MainActivity.kt` is Android's: the
//! page kept clear of the notch, the home bar and the keyboard, and the
//! room around it painted in the page's colour. UIKit is called straight
//! from here, so the Xcode project (`gen/apple`) holds no code of ours.

use std::{cell::Cell, ptr::null_mut, rc::Rc};

use block2::RcBlock;
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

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
        let (foot, keys, edge): (*mut AnyObject, *mut AnyObject, *mut AnyObject) = (msg_send![page, bottomAnchor], msg_send![keyboard, topAnchor], msg_send![safe, bottomAnchor]);
        follow_keyboard(pin(foot, keys), pinned(foot, edge));

        // The room under the page, by the home bar, and beside it, where an iPhone Duo keeps its clock, from the foot
        // of the page's top row down: behind the page, with no colour of its own until `paint_foot`.
        let foot: *mut AnyObject = msg_send![class!(UIView), new];
        let _: () = msg_send![foot, setTag: FOOT];
        let _: () = msg_send![foot, setUserInteractionEnabled: false];
        let _: () = msg_send![foot, setTranslatesAutoresizingMaskIntoConstraints: false];
        let _: () = msg_send![around, insertSubview: foot, atIndex: 0isize];
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![foot, topAnchor], msg_send![page, topAnchor]);
        let _: () = msg_send![&*pin(a, b), setConstant: TOP_ROW];
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![foot, bottomAnchor], msg_send![around, bottomAnchor]);
        pin(a, b);
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![foot, leadingAnchor], msg_send![around, leadingAnchor]);
        pin(a, b);
        let (a, b): (*mut AnyObject, *mut AnyObject) = (msg_send![foot, trailingAnchor], msg_send![around, trailingAnchor]);
        pin(a, b);
    }
}

/// The height of settings' top row, which is in the background's colour (`h-14`, Settings.tsx).
const TOP_ROW: f64 = 56.0;

/// The room's tag among the views around the page.
const FOOT: isize = 0x7464;

/// Paints the room under and beside the page alone, for a page that isn't in
/// the app's background colour (settings); `None`: as the room above.
pub fn paint_foot(webview: &tauri::webview::PlatformWebview, color: Option<(u8, u8, u8)>) {
    let page: *mut AnyObject = webview.inner().cast();
    // SAFETY: as in `fit`; a message to nil does nothing, and nil is no colour.
    unsafe {
        let color = color.map_or(null_mut(), |color| ui_color(color));
        let around: *mut AnyObject = msg_send![page, superview];
        let foot: *mut AnyObject = msg_send![around, viewWithTag: FOOT];
        let _: () = msg_send![foot, setBackgroundColor: color];
    }
}

fn ui_color((r, g, b): (u8, u8, u8)) -> *mut AnyObject {
    let part = |c: u8| f64::from(c) / 255.0;
    // SAFETY: a class method for any thread, with the types it declares.
    unsafe { msg_send![class!(UIColor), colorWithRed: part(r), green: part(g), blue: part(b), alpha: 1.0f64] }
}

/// Has the page's foot at the keyboard's top (`keys`) only while there is a
/// keyboard, and else at the safe area's (`edge`). The keyboard's guide says
/// both by itself, but on iOS 26 it stays up by the height of the bar over
/// the keys (68 points) once they are gone, and the page kept a blank strip
/// under it until the next start (simulators of an SE and a 13 mini, 2026-12-25).
///
/// SAFETY: two live constraints, on the main thread.
unsafe fn follow_keyboard(keys: Retained<AnyObject>, edge: Retained<AnyObject>) {
    // A keyboard that comes back as one goes: the last word is what holds.
    let up = Rc::new(Cell::new(false));
    let place = Rc::new(move |up: bool| {
        // One off before the other is on: both at once can't hold.
        let (off, on) = if up { (&edge, &keys) } else { (&keys, &edge) };
        // SAFETY: as this function's; the notes come on the main queue.
        unsafe {
            let _: () = msg_send![&**off, setActive: false];
            let _: () = msg_send![&**on, setActive: true];
        }
    });
    let heard = |name: &std::ffi::CStr, then: Box<dyn Fn()>| {
        let block = RcBlock::new(move |_note: *mut AnyObject| then());
        // SAFETY: the centre copies the block and keeps it for the app's life, as the page is; the names are the
        // values of UIKit's constants.
        unsafe {
            let centre: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let main: *mut AnyObject = msg_send![class!(NSOperationQueue), mainQueue];
            let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
            let _: *mut AnyObject = msg_send![centre, addObserverForName: name, object: null_mut::<AnyObject>(), queue: main, usingBlock: &*block];
        }
    };
    let (now, put) = (up.clone(), place.clone());
    heard(c"UIKeyboardWillShowNotification", Box::new(move || (now.set(true), put(true)).1));
    let now = up.clone();
    heard(c"UIKeyboardWillHideNotification", Box::new(move || now.set(false)));
    // Once gone, so the page still comes down with it.
    heard(c"UIKeyboardDidHideNotification", Box::new(move || if !up.get() { place(false) }));
}

/// The constraint of `anchor` at `to`, not yet on.
///
/// SAFETY: two live anchors of the same axis, on the main thread.
unsafe fn pinned(anchor: *mut AnyObject, to: *mut AnyObject) -> Retained<AnyObject> {
    unsafe { msg_send![anchor, constraintEqualToAnchor: to] }
}

/// `pinned`, and on.
///
/// SAFETY: as `pinned`.
pub(crate) unsafe fn pin(anchor: *mut AnyObject, to: *mut AnyObject) -> Retained<AnyObject> {
    unsafe {
        let constraint = pinned(anchor, to);
        let _: () = msg_send![&*constraint, setActive: true];
        constraint
    }
}

/// Paints the room around the page, and has the status bar and the keyboard
/// follow the app's theme: `Some(dark)`, or `None` to follow the phone. The
/// style is the window's, so with a theme of the app's own the page's
/// `prefers-color-scheme` says that theme too; `None` gives it back.
pub fn paint(webview: &tauri::webview::PlatformWebview, color: (u8, u8, u8), dark: Option<bool>) {
    let page: *mut AnyObject = webview.inner().cast();
    // UIUserInterfaceStyle: unspecified, light, dark.
    let style: isize = dark.map_or(0, |dark| if dark { 2 } else { 1 });
    // SAFETY: as in `fit`; a message to nil does nothing.
    unsafe {
        let color = ui_color(color);
        let around: *mut AnyObject = msg_send![page, superview];
        let window: *mut AnyObject = msg_send![page, window];
        let _: () = msg_send![around, setBackgroundColor: color];
        let _: () = msg_send![window, setOverrideUserInterfaceStyle: style];
    }
}
