//! An image's right-click menu (`show_image`): Open, Save a Copy…, Copy
//! Image; the chosen item goes back to the page as an `image-menu` event
//! (`src/viewer.ts`), which knows the image. A native GTK menu.
//!
//! The note's own right-click menu was one too, until 2026-11-21: it is drawn
//! by the page now (`src/ContextMenu.tsx`; the developer: GTK's was
//! "barebone and ugly", and Tauri can't style it).

use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, Runtime, Window,
    menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem},
};

/// `(id, label)`; `None` is a separator.
type Item = Option<(&'static str, &'static str)>;

fn items<R: Runtime>(app: &AppHandle<R>, list: &[Item], language: &str) -> tauri::Result<Vec<Box<dyn IsMenuItem<R>>>> {
    list.iter()
        .map(|item| -> tauri::Result<Box<dyn IsMenuItem<R>>> {
            Ok(match item {
                None => Box::new(PredefinedMenuItem::separator(app)?),
                Some((id, label)) => Box::new(MenuItem::with_id(app, *id, todayd_core::locale::t(language, label), true, None::<&str>)?),
            })
        })
        .collect()
}

/// The id prefix of an image's menu items; the rest goes to the page as an
/// `image-menu` event (`src/viewer.ts`), which knows the image.
pub const IMAGE: &str = "image:";

/// An image's items, in English: shown in the language in use (`todayd_core::locale`). WebKit's own menu on an image (Open Image in New
/// Window, Save Image As…) does nothing in the app's webview.
const IMAGE_ITEMS: &[Item] = &[
    Some(("image:open", "Open")),
    Some(("image:save", "Save a Copy…")),
    Some(("image:copy", "Copy Image")),
];

/// Opens the menu of an image of the journal at `x`, `y` (logical pixels
/// from the window's top left). The position must be given: without one GTK
/// places the menu by the pointer's screen position, which Wayland doesn't
/// reveal, and it lands in the wrong place. `language` is the one the page is in (`ko`, or English).
pub fn show_image<R: Runtime>(window: &Window<R>, x: f64, y: f64, language: &str) -> tauri::Result<()> {
    let app = window.app_handle();
    let all = items(app, IMAGE_ITEMS, language)?;
    let menu = Menu::with_items(app, &all.iter().map(|i| i.as_ref()).collect::<Vec<_>>())?;
    window.popup_menu_at(&menu, LogicalPosition::new(x, y))
}

/// Passes a chosen item of an image's menu on to the webview.
pub fn forward_image<R: Runtime>(app: &AppHandle<R>, item: &str) {
    if let Err(e) = app.emit("image-menu", item) {
        eprintln!("image menu event {item} not sent: {e}");
    }
}
