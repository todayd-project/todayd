# Todayd

An agent that turns quick bursts of thought into a living knowledge base.

You write your day as it happens, in a daily log on plain markdown files. The agent lives in that log: it answers there, and gathers what you wrote into notes by subject that stay current as you keep writing. The files on disk are the source of truth, and the app never rewrites them in ways you didn't ask for.

The name reads as "today daemon".

## What is here

| Path | Holds |
|---|---|
| `src/`, `src-tauri/` | The app, for Linux, macOS and Android: Tauri 2, Rust, React, CodeMirror 6 |
| `core/` | What the app and the pod share: the day log's format, journals, notes, search, sync, templates |
| `pod/` | The pod: a small server that keeps a person's devices in step and runs the agent |
| `pod/aws-nitro/` | A pod in a sandbox its host can't read (AWS Nitro): the guest's init, the host's session service and router, and what builds the image |
| `mcp/` | An MCP server over a journal's files |

The hosted service at `todayd.app` runs pods from this source. Its control plane (accounts, sessions, credits) is not in this repository.

## Checking a hosted pod's image

Before the app sends anything to a hosted pod, it checks AWS's signed measurement of the sandbox against a list of good images. That list is public: `images.json` in [todayd-project/todayd-images](https://github.com/todayd-project/todayd-images). An image built from this repository is listed with the commit it was built from; the images listed before the source was opened name none.

`pod/aws-nitro/build-image.sh` builds the image's files. Their inputs are pinned by hash or by day, so that one commit gives the same files on any machine. What is not there yet: a way to work out the measurement from those files without booting them on the service's host, so today the list is the operator's word that an image is that commit.

## Building

Toolchains come from [mise](https://mise.jdx.dev) (`mise.toml`: Rust stable, Node, pnpm).

```
pnpm install
pnpm tauri dev          # the app, with hot reload
cargo test --workspace  # Rust tests
pnpm test               # editor tests
pnpm build              # type-check and bundle the frontend
```

## Licence

MIT: see `LICENSE`, and `NOTICE` for what is bundled from others. To report a security problem, see `SECURITY.md`.
