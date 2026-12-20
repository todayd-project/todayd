// A shortcut's words on this computer. The keys themselves need nothing:
// CodeMirror's `Mod-` is Cmd on a Mac and Ctrl elsewhere (Editor.tsx,
// entries.ts, format.ts). Only what the app says of them differs.

/** A Mac, whose shortcuts are on Cmd; CodeMirror looks at the same thing for `Mod-`. */
export const isMac = /Mac/.test(navigator.platform);

/**
 * A shortcut, or a sentence that names some, as this computer has it, from
 * how it is written for Linux: `Ctrl+B` is `⌘B` on a Mac and
 * `Ctrl+Shift+Enter` is `⇧⌘Enter` and `Alt+Enter` is `⌥Enter`, as a Mac's menus write them. `mac` is
 * for the tests.
 */
export function keysHere(keys: string, mac = isMac): string {
  return mac ? keys.replace(/Ctrl\+Shift\+/g, "⇧⌘").replace(/Ctrl\+/g, "⌘").replace(/Alt\+/g, "⌥") : keys;
}
