# Epic: Images in the log

Status: done (2026-10-18; all five stories checked in the running app).

## Goal

I can put images in my day log as easily as text, and see them there. The image is a real file next to my notes, and the entry holds an ordinary markdown image link, so the log still reads well in Obsidian, GitHub or any other markdown app.

When this epic is done, I can:

- drop an image file onto the window, pick one from a file dialog, or paste one from the clipboard (a screenshot, say), and it appears in the entry I'm writing,
- see an image link marked as an image, and click it to show the image under it (and click again to hide it), on any day, including links I wrote by hand; the choice is kept in the note.

Use cases covered (`use-cases.md`): Add images to my log. Settles the "Attachments" gap for images, and "Seeing entries rendered" for images only.

## Out of scope

Other attachments (PDFs, audio, any non-image file), resizing or compressing images, captions, cleaning up images no entry links to any more, images from web URLs, and phone sharing (it will reuse IMG-1 later). Rendering the rest of the markdown (headings, lists, links) stays as it is: styled raw text.

## Decided (2026-10-18)

- **Where images live**: the app copies the image into `attachments/<day>/` in the journal folder, keeping its file name; `<day>` is the date of the day file it is added to. The original is never moved or changed. The day list already ignores subfolders.
- **How they show** (changed the same day, after trying the first version): the link stays as text, styled as an image link. Clicking it shows the image under the line; clicking again hides it. Shown or hidden is kept in the note, so it survives a restart. A link whose file is missing gets a warning with an exclamation mark, not a placeholder. (First version: the image replaced its link line, with the link text shown while the cursor was on the line.)
- **Ways to add**: drop a file, pick from a file dialog, paste from the clipboard.

## Stories

Status values: done, partly done, to do.

### IMG-1 Keep an image in the journal

Status: done (2026-10-18; Rust and unit tests only, not called from the UI until IMG-3 to IMG-5)

Adding an image copies it into the journal and gives back the link the entry needs. Every way of adding (IMG-3 to IMG-5, and later phone shares) goes through this.

Done when:

- The image is copied to `attachments/<day>/<original name>`; folders are created as needed.
- An existing file is never overwritten: a name that is taken gets a number (`whiteboard-2.jpg`), unless the existing file is the very same image, which is then reused.
- The entry gets a markdown image link with a path relative to the journal folder, which other markdown apps resolve from the day file (`![whiteboard](attachments/2026-10-18/whiteboard.jpg)`). Names with spaces or odd characters still give a working link.
- Only image files are accepted (PNG, JPEG, GIF, WebP, SVG to start); anything else is refused with a plain message and nothing is copied.
- Writes follow the journal's file-safety rules (temp file and rename; nothing written outside the journal).

Design notes:

- All in Rust (`journal.rs` or a new `attachments.rs`), with unit tests. One command takes a source path (drop, dialog) and one takes bytes plus a suggested name (paste).
- A pasted image has no name: it gets one from the time, such as `pasted-0912.png`.

Done so far (2026-10-18):

- `src-tauri/src/attachments.rs`, with 7 tests: copying with the name kept, numbered names and reuse of the same image, refusing non-images (by extension *and* content, so a renamed text file or a JPEG called `.png` is refused), safe names, pasted names, bad dates, and symlinks never written through.
- Names: characters that break a link or a path (`[ ] ( ) < > # % ? * : " | \` and backticks) become `-`, leading dots go; spaces and non-ASCII letters stay, with spaces written as `%20` in the link. IMG-2 has to decode `%20` (and any other percent-encoding in hand-written links) when finding the file.
- Commands `add_image_file` (date, source path) and `add_pasted_image` (raw bytes as the request body). `add_pasted_image` was replaced in IMG-5 by `paste_image`, which reads the clipboard in Rust.

### IMG-2 Show an image from its link

Status: done (2026-10-18; the developer tried it in the running app and approved the look. Clicking a link saved `<!-- shown -->` to the file, seen 07:49)

Image links are marked as images, and each can be shown or hidden under its line, on today and on past days alike.

Done when:

- An image link to a file inside the journal, anywhere in a line (changed 2026-10-18: it used to have to be alone on its line), shows as text highlighted as an image link (link colour; no icon).
- Clicking the link shows the image under its line (several in link order), scaled to the editor's width (and not taller than about the window). Clicking it again hides the image.
- Shown or hidden is kept in the note, so a shown image is still shown after a restart, and in Todayd on any device. Other markdown apps don't show the marker.
- A link to a missing file, or to a path outside the journal, gets a short warning with an exclamation mark after it, instead of an image.
- Hand-written links work the same as ones the app added. Showing or hiding doesn't mark the entry as edited.

Design notes:

- The state is a `<!-- shown -->` comment right after the link on its line (`![sunrise](attachments/2026-10-18/sunrise.png) <!-- shown -->`), following the convention of putting Todayd metadata in HTML comments. Clicking adds or removes it; it is an ordinary change (autosaved, Ctrl+Z takes it back). The comment is never shown in the editor, and the cursor steps over it (changed 2026-10-18: it used to show while the cursor was on the line).
- A click on the link toggles instead of placing the cursor. The link is edited with the keyboard or by clicking beside it; a click with Shift, Ctrl or Alt places the cursor as usual.
- The webview can't read files on disk by itself; Rust serves images to it, only from the open journal folder.

Done so far (2026-10-18):

- Rust serves images over a `journal://` URL scheme (`serve_image` in `lib.rs`, `Journal::image` in `attachments.rs`): any image file inside the open journal, nothing outside it (`..`, absolute paths, symlinks out). Chosen over Tauri's asset protocol so the "inside the journal" rule is Rust code with tests, not a scope in config. `images_exist` tells the editor which linked images are missing.
- `src/images.ts`: link styling, click to toggle, the image as a block under the line, the "⚠ Image not found" warning (checked when the day opens, after edits and on window focus). Web URLs and images inside a sentence stay plain text.
- First version (image replacing its link, with Edit link and Copy buttons on hover and a Backspace guard) was built, tried and replaced the same day.
- Seen in the running app (2026-10-18): text typed after a shown image's link stayed on its line, after the hidden `<!-- shown -->`, and the image stayed shown.
- Test day: `test-journal/2026-10-16.md` with images in `test-journal/attachments/2026-10-16/`: a shown link, a `%20` name, angle brackets with a title, missing and outside-the-journal files, and links that stay text. Today's `My Journal` day has a 07:29 test entry too.

### IMG-3 Drop an image onto the window

Status: done (2026-10-18; checked in the running app)

Done when:

- Dropping one or more image files on the window adds each as a link on its own line at the cursor, in the open day (today or a past day). Done.
- On today, dropping follows the same rules for starting a new entry as typing (after the 15-minute pause, a new entry starts). Done.
- The link shows at once, with the image hidden until clicked (IMG-2's default), the change autosaves, and Ctrl+Z takes it back (the copied file stays). Done.
- Dropping a non-image file says so and changes nothing. Done.

Design notes: Tauri reports dropped files with their paths through its own drag-and-drop event, not the browser's.

Done so far (2026-10-18):

- `Editor.tsx` listens to Tauri's drag-and-drop event; a dashed outline shows while files are over the window. The files go through `add_image_file` (since IMG-4, `add_image_files`); refused files are named in the error bar, and the images among them are still added. A read-only day refuses the drop.
- `insertImageLinks` (`images.ts`): the links go on the cursor's line if it is blank, otherwise on new lines under it (under the header when the cursor is on one). Where the files are dropped in the window doesn't matter, only the cursor.
- The pause rule is shared with typing: `startEntryForInsert` in `entries.ts` runs the same check the typing handler uses. Dropping into an earlier entry stamps it as edited, like typing.
- Seen in the running app (2026-10-18): `Cat03.jpg` dropped from the file manager was copied to `attachments/2026-10-18/` and its link added on its own line at the end of today's last entry (no new entry, as the last edit was recent). A second drop (`Golde33443.jpg`) went on the line under it.
- Checked by the developer (2026-10-18): the outline, a new entry after the pause, a mix of image and non-image files, dropping the same image twice, and Ctrl+Z all work as expected.
- Sample files for trying it: a few files (a cat photo from Wikimedia Commons, a PNG with a space in its name, a text file).

### IMG-4 Pick an image from a file dialog

Status: done (2026-10-18; checked in the running app)

Done when:

- A keyboard shortcut (listed in settings), or a + button in the note's header, opens the native file picker filtered to images; picking one or more adds them as in IMG-3. (The button was asked for on 2026-10-18; it is meant to add other media too once they are supported.)
- Cancelling the dialog changes nothing.

Design notes: the dialog is opened from Rust, like the journal folder picker.

Done so far (2026-10-18):

- Ctrl+O (listed in settings, next to a new Ctrl+V row) calls `pick_images`, which opens the native picker (several files, filtered to PNG, JPEG, GIF, WebP, SVG) and adds the chosen files. Cancelling returns an empty result and changes nothing.
- A + button at the right end of the header's Today line (also on past days) does the same as Ctrl+O; tooltip "Add images (Ctrl+O)". `pickImages` and `addImages` live in `images.ts`, shared by the editor and `App.tsx`. Not to be confused with the + button for new entries that was dropped in MVP-5.
- Drop and dialog now share `Journal::add_image_files` (tested): it adds each file and names the ones it couldn't add, with the reason unless it is "not an image". The command `add_image_files` replaced the single-file `add_image_file`. The editor inserts the links with the same `addImages` helper for both.
- Seen in the running app (2026-10-18): Ctrl+O picked `Kittyply_edit1.jpg`; it was copied and linked in a new 08:28 entry. Later checked (2026-10-18): the + button, picking several files, cancelling, and the filter work as expected.
- The 08:03 entry's `edited 08:28` stamp came from typing at the end of its last line after a 25-minute pause, which the pause rule then didn't count as a new entry. Fixed with the new pause rule (`decisions.md`, 2026-10-18): the pause is read from the last entry's update time, and the end of the last text line counts as the end of the log.

### IMG-5 Paste an image from the clipboard

Status: done (2026-10-18; pasting seen working in the running app)

Done when:

- Ctrl+V with an image on the clipboard (a screenshot, an image copied from a browser) adds it as in IMG-3, named from the time.
- Pasting text works exactly as before.

Design notes: whether WebKitGTK hands the pasted image to the webview, or Rust has to read the clipboard, is to be found out first. (Rust has to; see below.)

Done so far (2026-10-18):

- Found out: WebKitGTK does not pass clipboard images to the page. Tried in the running app: an image put on the clipboard with `wl-copy` showed no clipboard types at all, and "Copy image" in Chrome showed only `text/html`.
- So Rust reads the clipboard: command `paste_image` (`lib.rs`) uses the `arboard` crate (with Wayland support) and encodes the pixels as PNG (`encode_png` in `attachments.rs`, tested). A pasted image is therefore always a PNG, whatever it was copied as. The webview-bytes command was removed.
- The `paste` handler in `Editor.tsx`: when the clipboard has no plain text, it asks `paste_image` and inserts the link with `insertImageLinks` (same rules as a drop, including a new entry after the pause on today). Anything with plain text pastes as before.
- Seen in the running app (2026-10-18): two pastes saved `pasted-0800.png` (736×973) and `pasted-0801.png`, and the first link went into today's entry. The second has no link (probably undone; the file stays, as designed).
- Files are large (1.3 MB for 736×973) because they are saved as RGBA PNG with default compression. Stronger compression is a possible later improvement.

Order: IMG-1, then IMG-2 (checked with hand-written links in `test-journal/`), then IMG-3, IMG-5, IMG-4.

## Open questions

- Removing an image's link leaves its file in `attachments/`. The app never deletes files on its own; whether to offer a cleanup later is for the backlog.
- Very large images are copied as they are. Fine for a desktop journal; revisit with sync to the pod.
- Formats WebKitGTK can't show (HEIC from a phone) are out for now; they come back with phone sharing.
