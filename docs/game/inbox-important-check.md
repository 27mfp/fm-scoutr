# Inbox importance: independent read budget and evidence gate (#285)

Base `f8d33c7`, after #326. Run `dotnet run --project plugin/tests/InboxMarkTests`
with .NET 6. These tests exercise MarkStep with synthetic channels, not a game
or the ABI of the deployed DLL.

The old timer allowed two read replacements, but an inbox list callback
could replace a leaf outside that counter. A2 limits **all** independent
post-dispatch importance reads to three, sharing the budget between timer and
generation changes. It never replays the write, never verifies from the
write channel, and never accepts a value from a retired list generation.
After a third leaf is invalidated the operation is unverified. A valid final
leaf can still succeed. The normal watchdog, manager/ID check, cleanup and
read/unread dispatch are unchanged.

## This does not establish an importance setter

On FM 27.2.1 the [reported probe](https://github.com/27mfp/fm-scoutr/issues/285#issuecomment-7745906674)
saw three independent leaves, last callback false, last live node false.
That run did not demonstrate excess subscriptions. The budget fix is **not**
a claim to have resolved the absent star. The subsequent PT observation
found a read message with important=false, no star on hover or in context,
and only bulk marking and next-priority options in PortalMessagesTool.
None is evidence of a per-message toggle. No native action was recorded.

Do not click a substitute, start an event recording, or retry important.
A missing control is a blocker, not proof that the property is writable
or read-only. The minimum evidence needed is a real, visible per-message
control with the owning view, UI type, label and enabled state, or documented
native metadata proving the supported action and target semantics.

For an optional bounded **read only** in the [isolated desktop](README.md#isolated-desktop-for-live-tests),
with PortalMessagesTool already visible on a disposable copy, this stem is
shared by English and Portuguese. Run once; do not act on a text match:

```sh
set -o pipefail
fm tool game_ui_find --args '{"text":"important","limit":20}' |
  jq '{complete,candidates:[.matches[] | select(.shown) | {path,type,button,enabled}]}'
```

A body or other label can match; an icon can have no text. A truncated
scan or no actionable candidate leaves #285 open. Keep raw records, text,
names, source paths with identities and saves private. A future verified
implementation must prove one intended target and independent fresh
read-back of that same ID, plus no write on an already-starred message.
