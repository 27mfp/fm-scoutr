# Lucide icons for Scoutr

Source: https://github.com/lucide-icons/lucide

Version: `1.81.0` (pinned release, 26 November 2026).

The SVG files in this folder are an intentionally small subset of the official Lucide icon pack.
They are embedded in the Scoutr binary by `src/icons.rs`; no icon CDN or runtime access to this
folder is required. The source files are redistributed without changes.

Licenses: ISC, with additional MIT attribution for icons derived from Feather. The full upstream
copyright and license notices are retained in [`LICENSE`](LICENSE), which is included in release
archives and the local installation.

Keep new icons from the same pinned upstream version and add their embedded mapping to
`src/icons.rs`. Do not use unlicensed Football Manager team logos as UI system icons.

## Agent logos

`brand-claude.svg`, `brand-openai.svg` and `brand-googlegemini.svg` are from
[Simple Icons](https://github.com/simple-icons/simple-icons) `15.22.0` (CC0 1.0), with the `<title>`
removed and `fill="currentColor"` added so the window can tint them. They identify which agent the
Chat runs, in the Chat panel, the conversation list and Settings → Chat. The marks remain trademarks
of Anthropic, OpenAI and Google; use them only to name the agent, never as Scoutr's own branding.
