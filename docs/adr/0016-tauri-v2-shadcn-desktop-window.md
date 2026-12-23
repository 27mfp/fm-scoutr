---
status: accepted
date: 2026-12-21
---

# 0016: Tauri v2 and React / shadcn/ui for the next-generation desktop window

## Context

ADR 0002 chose `gpui 0.2.2` with `gpui-component 0.5.1` because a virtualized data table was required and no lighter Rust GUI shipped one at the time. That stack is now pinned permanently (`gpui-component 0.10` cannot compile with `gpui 0.2.2`), drags in the vendored Linux `xattr` patch (ADR 0005), produces slow release builds, and forces hand-coded imperative rendering for rich data visualization and AI chat UX (streaming `MessageScroller`, provider-grouped searchable `ModelSelector`, radar attribute charts, 2D tactical pitch, split-pane inbox, and categorized settings).

Meanwhile, all domain logic (`fm-core`, `fm-store`, `fm-mcp`, and the extracted pure-Rust `fm-chat` ACP engine) is completely independent of GPUI. Electron is undesirable because users run Football Manager alongside Scoutr on 16 GB machines and cannot afford a bundled Chromium + Node runtime.

## Decision

Introduce `crates/fm-desktop` (Tauri v2, binary `fm-scoutr-next`) paired with `ui/` (React 19, TypeScript, Vite, Tailwind CSS v4, and shadcn/ui Base UI + AI Elements) alongside `crates/fm-app` during migration:

- **Native system WebView**: uses WebKitGTK 4.1 on Linux and WebView2 on Windows (no bundled browser), keeping binary size and idle RAM low.
- **Rust-owned data & zero-copy media**: SQLite runs in WAL mode with bounded cache (`cache_size = -16000`), only one active snapshot index lives in Rust memory at a time, all filtering/sorting/FTS5 runs in Rust with windowed IPC slices (`offset`/`limit`) feeding `@tanstack/react-virtual`, and local graphics packs stream through a zero-copy `scoutr-art://` URI scheme.
- **Frame-coalesced ACP streaming**: `crates/fm-chat` and `fm-desktop` coalesce rapid agent deltas on a 20 ms cadence and lazily spawn the chosen ACP agent (defaulting to OpenCode via `opencode acp` under `Fence::OpenCode`).
- **Linux Wayland + NVIDIA resilience**: `fm-scoutr-next` automatically guards WebKitGTK DMABUF rendering when NVIDIA + Wayland is detected (opt-out via `FM_SCOUTR_KEEP_DMABUF=1`).

## Consequences

- Supersedes ADR 0002 for new desktop UI work; once `fm-scoutr-next` replaces `fm-scoutr` and `crates/fm-app` is retired, ADR 0005 (`vendor/xattr`) can also be removed.
- The same `ui/` bundle targets both Linux (WebKitGTK) and Windows (WebView2) without duplicating UI code.
- `fm-scoutr-next` retains the `mcp`, `acp-gate`, and `pi-chat` stdio subcommands prior to WebView initialization so the Chat agent continues to launch the same executable under `fm_mcp::Policy`.
