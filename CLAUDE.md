# Todayd

An agent that turns quick bursts of thought into a living knowledge base: a daily journal on plain markdown files with an agent in it, as a desktop and phone app (Tauri 2, Rust, React, CodeMirror 6). The files on disk are the source of truth; the app must never rewrite them in ways the user didn't ask for.

The name reads as "today daemon". The theme of the app and its backend services is a good day: having a productive day every day.

## Working in this repository

- The Rust is formatted by hand: do not run `cargo fmt` over it.
- Where logic could live in Rust or in the webview, put it in Rust (`core/` is shared by the app and the pod).
- A change comes with its tests: Rust tests beside the code or in `tests/`, editor tests in `src/*.test.ts(x)` (Vitest).
- Test data is made up. Nothing from a real journal, account or deployment goes into the repository: no real names, addresses, pod names or hosts.
- The design notes are in `docs/`: `architecture.md` first, then the area the change touches; update them when structure or rules change. A comment or note that cites a `docs/…` file that is not there points at notes kept privately (the service's operation, the security reviews, the day-to-day status).

## Layout

| Path | Holds |
|---|---|
| `core/` | The day log's format, journals, notes, search, sync, templates, and the client side of a private pod (attestation, sessions) |
| `src/`, `src-tauri/` | The app: React and CodeMirror in the webview, Tauri and Rust behind it; `src-tauri/gen/android` is the Android project |
| `pod/` | The pod: the server a person's devices sync through, and its agent |
| `pod/aws-nitro/` | A pod in a sandbox its host can't read: the guest's init, the host's session service and router, and what builds the image |
| `mcp/` | An MCP server over a journal's files |
| `docs/` | The design notes: `architecture.md` (overview and the rules that hold everywhere), `areas/` (one file per area: how it works and why), `decisions.md`, `use-cases.md`, `epics/` (the stories behind what was built; finished ones in `epics/done/`) |

## Commands

- `pnpm tauri dev`: run the app with hot reload.
- `cargo test --workspace` at the repo root: Rust tests (the `core` crate and the app in `src-tauri`). `pnpm test`: editor tests (Vitest). `pnpm build`: type-check and bundle the frontend.
- Toolchains come from `mise` (Rust stable, Node 26, pnpm 12).

## Licence

MIT (`LICENSE`); what is bundled from others is in `NOTICE`. To report a security problem, see `SECURITY.md`.
