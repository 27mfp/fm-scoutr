# Implementation plans

Historical record: these plans were delivered between 2026-11-22 and 2026-11-30. Live status is
[`../roadmap.md`](../roadmap.md); the plans themselves are under [`archive/`](archive/).

| Order | Plan | Priority | Effort | Status |
|---|---|---|---|---|
| 001 | [Publish patches after verification](archive/001-publish-verified-patches.md) | P1 | M | DONE (`dde81df`) |
| 002 | [Publish backups only after validation](archive/002-publish-validated-backups.md) | P1 | M | DONE (`f0e4902`) |
| 003 | [Refresh catalog tabs after import](archive/003-refresh-catalog-after-import.md) | P2 | S | DONE (`bb66314`) |
| 004 | [Wave 1: close the gap with live editors](archive/004-wave-1.md) | P1 | L | DONE (branch `wave-1`) |
| 005 | [Wave 2: editing, bulk edits and presets](archive/005-wave-2.md) | P1 | L | DONE (branch `wave-2`) |
| 006 | [MCP tool names](archive/006-mcp-tool-names.md) | P1 | M | DONE (branch `reorg/rust-mcp`) |
| 007 | [One response shape for every MCP tool](archive/007-mcp-response-shape.md) | P1 | M | DONE; read-back in the lineup tools only (branch `reorg/rust-mcp`) |
| 008 | [Read and set tactical roles](008-tactical-roles.md) | P1 | M | IMPLEMENTED, uncommitted (branch `mcp/tactic-roles`) |

Plan 003 was independent. Plans 001 and 002 shared the `tempfile` dependency and the lockfile, so
001 landed first; the backup behavior has no runtime dependency on the patch behavior.

## Audit scope

Reviewed the save write paths, backup and restore, catalog import completion, and their existing
tests and CI gates. The quick pass excluded an exhaustive review of all 32 table decoders,
dependency advisories, release packaging, performance benchmarks, and testing inside Football
Manager.

## Findings considered and rejected

- Imported tables being served directly from the save in the Tables pane is intentional. `start_tables`
  documents that path. The refresh finding applied to the catalog-backed Clubs and Staff views.
- Restore tolerating an unreadable in-game date is a documented policy in `backup::restore`. The
  backup plan preserves that policy and the career check.
- Replacing the vendored `xattr` workaround is outside this pass; [`../adr/0005-vendor-and-patch-xattr.md`](../adr/0005-vendor-and-patch-xattr.md)
  records why it exists.
