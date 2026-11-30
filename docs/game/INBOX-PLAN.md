# INBOX-PLAN — in-process reader for the FM27 inbox

Evidence: `ge-check-api-classes.tsv`, `-methods.tsv`, `-fields.tsv`, `-statics.tsv` (20 004 classes,
142 649 methods, 91 115 fields, 143 images). Every identifier below was grep-verified as an exact
`class / member / param_count / pointer` row. Anything the dump is silent about is marked **[SILENT]**.

## 0. Object-model facts to rely on

* Field offsets are absolute from the managed object start, header included: `m_id @16` on an
  `InteropReference`, and `FM.UI.NewsItemReference.m_uniqueID @32` (ref subclasses inherit `m_id@16`
  and own data starts at 32). Read `*(obj + offset)`.
* Offsets are per *declared* class; base fields are not re-listed.
* The dump has no return types, no param types and no field types. Arity is trustworthy; types are not.
* `00006ffff78020e0` is the generic-shared thunk shared by every zero-arg generic and `get_Instance`
  (`Singleton'1.get_Instance`, `GameSubsystems.Get`). A method on that pointer may secretly take a
  type token — see Unknowns U1.

## 1. Getting a live `NewsActionHandlerModule`

| image | namespace | class | methods | fields |
|---|---|---|---|---|
| `FM.UI.dll` | `FM.UI` | `NewsActionHandlerModule` | 57 | 56 |
| `SI.Core.dll` | *(empty)* | `GameModules` | 8 | 6 |
| `SI.Core.dll` | *(empty)* | `GameSubsystems` | 7 | 4 |

Primary: `GameModules.Get (0)` → `00006ffff78020e0` returns the live `GameModules` object.
The namespace column is empty — do not resolve `SI.Core.GameModules`.

Then either:
1. `GameModules.m_modules @32` (`m_modulesScripts @40`, `m_modulesObjects @48` are the parallel lists);
   enumerate and match the element whose IL2CPP class name is `NewsActionHandlerModule`.
2. `GameModules.InitGameModule (1)` `00006ffff8ee4940` if modules are not constructed yet (guard with
   `get_IsReady (0)` `00006ffff799b370`).
3. `GameSubsystems.Get (0)` / `TryGet (1)` `00006ffff77d7580`, statics `s_subsystems @0`, `s_typeToSubsystem @8`.

There is no `NewsActionHandlerModule.Instance`; across the dump only two FM classes have `get_Instance`
(`EditManagerAppearanceModule`, `ManagerCloseupShotGenerator`) and `api-statics.tsv` holds 8 rows.

## 2. The message collection and the item shape

**There is no managed list field or getter for the inbox.** `NewsActionHandlerModule` declares 56
fields; the only news-item state is:

| field | flags | off | meaning |
|---|---|---|---|
| `m_newsItemReference` | `0x1` | 232 | the currently open item only |
| `m_returnNewsItem` | `0x1` | 264 | "message to return to" |
| `m_speakToReference` | `0x1` | 240 | conversation handle |
| `m_currentManagerReference` | `0x1` | 344 | the human manager |
| `m_newsActionListAsset` | `0x1` | 24 | static UI-action config |

The only member that receives a collection is the UI list: `FM.UI.MessagesStreamedObjectList.SetList (1)`
`00006ffff7fa32c0` (base `SI.Bindable.StreamedObjectList.SetList (1)` `00006ffff8e7a420`), with
`OnMakeItem (0)`, `m_listScrollView @1816`, `m_unreadMessages @1872`, `m_currentUnreadCount @1964`,
`m_latestReadIndex @1884`. A row is `FM.UI.UpdateGridData` (`.ctor (6)`, fields `Panel @16`,
`ContainerKey @24`, `NewsItemReference @32`, `GridLayoutElement @40`, `MultiGridLayoutElement @48`,
`BindingRoot @56`) — i.e. `(key, NewsItemReference)` pairs.

One item is `FM.UI.NewsItemReference` (17 methods, 3 fields): `m_uniqueID @32` returned by `get_ID (0)` /
`get_Identifier (0)`; plus two static consts. Everything else — sender, subject, body, read flag,
response-required, deadline, tags, reply labels — is a **native property id**, read with:

```
NewsItemReference.GetProperties (1)                   00006ffff7d73b20
NewsItemReference.GetPropertyDescriptionInternal (1)  00006ffff7a28cb0   // desc -> name (native)
NewsItemReference.GetPropertyCountInternal (0)        00006ffff7d73b30
SI.Interop.InteropReference.TryGetValue (2)           00006ffff8f241b0
SI.Interop.InteropReference.TryGetProperty (2)        00006ffff8f24120
SI.Interop.InteropReference.ReadIDList (1)            00006ffff8f23ed0
SI.Interop.InteropUtils.TryCreateReference (2)        00006ffff8f24350
```

Reply options appear only as `NewsActionDataReference` bags:
`NewsResponseActionEventContext.m_responseActionDataReferences @176` (`m_responseId @160`,
`m_responseValue @164`, `m_newsItem @152`), plus `NewsActionHandlerModule.GetNewsActionDataFromValue (5)`
and `GetNewsActionType (0)/(1)`.

The typed `FM.UI.NewsItem` / `NewsItemList` live in image `FM.GameSimulation.dll` and are serialization
DTOs, not the inbox item.

## 3. Sender identity and job

The sender is a person reference, never a string, and not a field on the item:
`m_speakToReference @240`, `FM.UI.SpeakToActionEvent.get_NPC (0)`, `get_SpeakTo (0)`,
`PortalMessagesEvent.get_HumanReference (0)`, `ContinueManagerModule.m_humanStatusActionPersonRef @240`.
A `PersonReference` is a 19-method property bag with one field (`UID`): `GetProperties (1)` then
`GetPropertyDescriptionInternal (1)` for name/job. There is **no** `get_Name`/`get_Job`/`get_StaffRole`
anywhere in the dump. Job enums hold no strings; the human's own state has
`GameWorldTabsAndBookmarksModule.get_CurrentHumanJobState (0)` `00006ffff7abf690`.

## 4. What is not in the managed layer (ask at runtime)

1. Property names and ids for every item field — `GetPropertyDescriptionInternal (1)` is the only way.
2. The inbox collection itself: native only. The event ids confirm it
   (`EventFmxMarkAllHumanMessagesAsRead`, `EventFmxNewsResponseAction`, `EventFmxStoreLastOpenedMessage`…).
3. Record-id strings (`UiRecordID.NewsItem`, `ActionID.NewsLink`) are unexported constants — read them at
   runtime with `UIRecordUtils.GetUIRecordID (1)` or pass the record id back into
   `GameRecordSerialisation.ReadInteropReference (1)`.
4. Channel/property strings arrive through `GamePlugin.ChannelData.property @16/.key @24` and
   `GameInteropSubsystem.add_OnChannelDataChange (1)`.

## 5. Fallback ladder (null-safe)

1. `GameModules.Get (0)` → `m_modules @32` → type-name match.
2. `InitGameModule (1)` / `Start (0)`, retry a frame later.
3. `GameSubsystems.TryGet (1)` / `Get (0)`.
4. `FindObjectsOfType (1)` for `FM.UI.GameWorldPanel` → `m_gameModules @32` (main thread only).
5. Find the live `MessagesStreamedObjectList` in the panel tree and read what `SetList (1)` was given.
6. `HandleNewsAction (0)`, `RefreshNews (0)`, `OpenPortalMessagesTool (2)`,
   `IsMessagesToolOpenAndReady (0)` to force the panel to materialise rows, then recurse to 5.

## 6. Unknowns (check at runtime, never assume)

* U1 `GameModules.Get` arity: shared thunk; try zero-arg, then a generic instantiation.
* U2 `m_modules @32`: List, array, or the `m_modulesScripts`/`m_modulesObjects` pair?
* U3 Is `NewsActionHandlerModule` in `m_modules` at all, or built by `GameWorldPanel`?
* U4 Type of `m_newsItemReference @232` and what `MarkNewsAsLastOpened (1)` takes.
* U5 Whether the inbox is a property of `FM.UI.GameReference.get_Instance (0)` or `ContinueReference`.
* U6 The full property-id set per `NewsItemReference` (`GetPropertyCountInternal (0)` first).
* U7 Confirm `*(obj+32)` for `m_uniqueID` against a known id before trusting `@232`/`@344`.
* U8 Whether read flags/deadlines are per-item properties or only on the continue flow.

## Shortest promising path

1. `GameModules.Get (0)` → registry; match `NewsActionHandlerModule` by type name.
2. There is no managed collection: the module holds only the current item and the conversation handle.
3. Items are `NewsItemReference` (`m_uniqueID @32`); the rest are native property ids.
4. The inbox reaches the UI through `MessagesStreamedObjectList.SetList` — so the UI tree dump is the
   fastest semantic read of the list, and the property bags give the item details.
5. Sender/job and record ids are runtime strings: never hardcode them.
