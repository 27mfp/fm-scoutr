---
status: accepted
---

# Vendor and patch `xattr` instead of moving off `gpui`

## Context

`gpui → gpui_http_client → zed-async-tar → xattr 0.2.3` references `libc::ENOATTR`, which exists on
macOS and BSD but not on Linux, so the release build fails. Linux reports a missing attribute as
`ENODATA`. Moving off `gpui` would trade the whole window stack for a transitive build bug.

## Decision

Vendor `xattr` under `vendor/xattr`, map `ENOATTR` to `ENODATA` on Linux and Android, keep the
macOS constant elsewhere, and wire it with `[patch.crates-io] xattr = { path = "vendor/xattr" }`.

## Consequences

- The stack builds on Linux, and the patch is visible in the workspace `Cargo.toml` rather than in
  an out-of-band build script.
- One vendored crate must be revisited when `gpui` moves off that dependency path; `docs/design.md`
  records the exact patch.
- The vendor directory is part of the repository, so a fresh clone builds without network access to
  a fork.
