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
a claim to have resolved the absent star. The subsequent [PT observation](https://github.com/27mfp/fm-scoutr/issues/285#issuecomment-7748758699)
found a read message with important=false, no star on hover or in context,
and only bulk marking and next-priority options in PortalMessagesTool.
None is evidence of a per-message toggle. No native action was recorded.

Do not click a substitute, start an event recording, or retry important.
A missing control is a blocker, not proof that the property is writable
or read-only. The minimum evidence needed is a real, visible per-message
control with the owning view, UI type, label and enabled state, or documented
native metadata proving the supported action and target semantics.

For an optional bounded **read only** in an isolated desktop session,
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

## What would establish support

As of `0e6c13f` (#326 and #337), **per-message importance editing is
unverified**. The FM 27.2.1+2536568 dispatch and the PT inspection above
were separate observations. The latter did not send a write. Three leaves
and two *latest* values are not three complete histories. Neither a false
flag nor a missing star proves the property is universally read-only.

Until a supported control or native contract is identified, leave this part
of #285 blocked or explicitly scope it out. Do not treat #263 (national
player bindings), success on read/unread, or a passing fake as proof.

For a future, separately authorised validation on a disposable offline
copy, record the game build, plugin revision, language and view separately:

1. Establish one editable action for one uniquely resolved message owned
   by the current manager. Ambiguity must cause **zero** writes.
2. Demonstrate a real false-to-true transition after a single dispatch,
   confirmed independently on a fresh native read of the same manager and
   persistent message ID. A local echo or dispatch receipt is insufficient.
3. Check that the already-true case is a no-op, other messages and the read
   flag are unchanged, and an unverified result never triggers an automatic
   retry. Keep identifiers, contents and saves private.

## 2026-12-21 IL2CPP and `PortalMessagesTool` audit (FM27 build `27314995`)

A combined IL2CPP metadata inspection and isolated 1920×1080 live audit on FM27
build `27314995` (disposable copy) established why `important` cannot be toggled:

- **No native event in `FM.GamePlugin.dll`:** `InteropEventIDs` defines
  `EventFmxMarkPortalMessageAsRead = 75`, `EventFmxMarkPortalMessageAsUnread = 138`,
  `EventFmxMarkAllHumanMessagesAsRead = 99`, and
  `EventFmxMarkAllHumanMessagesAsUnread = 877224244`, with zero events or
  `HumanCanMark*` capability properties for `Important`, `Star`, or `Pin`.
- **No per-message UI toggle in `PortalMessagesTool`:** An exhaustive live scan
  of visible elements found 32 `SIButton`s, 0 `Toggle`s, 1 `SIDropdown`
  (`dropdown-icon-base`, containing only `Mark All Items as Read`,
  `Mark All Items as Unread`, and `Open next priority message`), 4 filter tabs
  (`All`, `Unread`, `New`, `Tasks`), and `NewsItemButton` rows bound only to
  `SetNewsActionDataOnPanelEventContext`.
- **Engine-assigned flag:** Live `game_inbox_list` observed `important: true,
  priority: false` assigned automatically by the engine on specific message
  categories (5 of 28 messages in the inspected inbox), while
  `UpdateChannelData` on `NewsItemIsImportant` left the flag `false` across all
  three independent read leaves.

Per-message `important` mutation is therefore explicitly scoped out of #285 on
FM27 build `27314995`. Revisit only if a future FM27 build adds a native event
or visible per-message control.
