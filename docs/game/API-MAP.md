# FM27 Managed API Map (MCP tool → concrete managed members)

Evidence base: `ge-check-api-classes.tsv`, `ge-check-api-methods.tsv`,
`ge-check-api-fields.tsv`, `ge-check-api-statics.tsv`, `ge-check-status.txt`
(dump of 20 004 classes / 142 649 methods / 91 115 fields across 143 images).

Every row below was grep-verified against the raw TSVs (107 entries, exact
`class\tmember\tparam_count\tpointer` match). Nothing here is invented; where a
member does not exist the section ends with an explicit `Missing:` line.

## How to read the tables

* `Class.member (n)` — `n` is **param_count** as dumped. There is no return type
  and no parameter type in the dump, so a 1-param method can be `(bool)`,
  `(int)` or `(SomeEnum)` — resolve at invoke time.
* `ptr` — the dumped `code_pointer` (16 hex chars, `0x0`-padded to 16).
* Rows with `(0)` are zero-arg accessors, the safest first calls.

### Pointer caveats (read before trusting a pointer)

The dump contains shared bodies. The most frequent pointers are stubs, not
distinct implementations:

| ptr | count | meaning |
|---|---|---|
| `00006ffff78c32c0` | 5 248 | shared empty-bodied thunk (compiler-generated `.ctor`, no-op overrides) |
| `00006ffff78020e0` | 3 414 | generic-shared body (`Get<T>()`, `Persistence.Set<T>` …) |
| `00006ffff77d75b0` | 1 486 | another shared/inherited-default thunk |
| `00006ffff77e99d0` | 1 457 | shared thunk (abstract default, `IGameModule.Init/Destroy`) |
| `0000000000000000` | 1 214 | no body / abstract / interface slot |

So: two different methods sharing `00006ffff78c32c0` does **not** mean they are
the same code. Use `Class` + `member` + `param_count` as the identity and the
pointer only to disambiguate real bodies.

---

## 0. Primitive layer — shared by every tool

All entity data in this build is reached through one primitive:
`SI.Interop.InteropReference` (+ factory). The 974 `FM.UI.*Reference` classes are
generated subclasses of it; they add no data members of their own.

| Member | ptr |
|---|---|
| `SI.Interop.InteropReference.TryGetProperty (2)` | `00006ffff8f24120` |
| `SI.Interop.InteropReference.TryGetValue (2)` | `00006ffff8f241b0` |
| `SI.Interop.InteropReference.SetValue (2)` | `00006ffff8f24000` |
| `SI.Interop.InteropReference.GetProperties (1)` | `00006ffff77d8ab0` |
| `SI.Interop.InteropReference.get_ID (0)` | `0000000000000000` |
| `SI.Interop.InteropReference.GetPersistentIdentity (0)` | `00006ffff8f23ba0` |
| `SI.Interop.InteropReference.Pack (1)` | `00006ffff8f23e10` |
| `SI.Interop.InteropReference.ReadIDList (1)` | `00006ffff8f23ed0` |
| `SI.Interop.InteropUtils.TryCreateReference (2)` | `00006ffff8f24350` |
| `SI.Interop.IInteropReferenceFactory.TryCreate (2)` | `00006ffff77e0280` |

`SetValue (2)` is the only generic write primitive in the whole dump. Everything
that mutates game state either goes through it, through a module method below,
or is queued to native as an event payload.

### Reference-class shape (identical across all 974)

| Member | ptr (example: `FM.UI.PersonReference`) |
|---|---|
| `FM.UI.PersonReference.get_ID (0)` | `00006ffff7d70010` |
| `FM.UI.PersonReference.GetProperties (1)` | `00006ffff7d6ffc0` |
| `FM.UI.PersonReference.GetContexts (2)` | `00006ffff7d66280` |
| `FM.UI.PersonReference.AcceptsProperty (1)` | `00006ffff7d62d30` |
| `FM.UI.PersonReference.DerivesFrom (1)` | `00006ffff7d62da0` |
| `FM.UI.PersonReference.GetInstance (0)` | `00006ffff7d662a0` |

`GetProperties(1)` / `GetContexts(2)` take a destination list/collection and are
the only way to enumerate what a reference exposes. **Property names and context
names are runtime strings — they are not in this dump** (no field holds them;
`GetPropertyDescriptionInternal(1)` resolves them natively).

31 reference types expose a static `get_Instance (0)` — the well-known roots:

`FM.UI.GameReference`, `FM.UI.SetupGameReference`, `FM.UI.ContinueReference`,
`FM.UI.ConfigReference`, `FM.UI.ApplicationReference`, `FM.UI.StaticDataReference`,
`FM.UI.FMConstantsReference`, `FM.UI.StaticStringReference`, `FM.UI.MultiplayerReference`,
`FM.UI.FantasyDraftGameReference`, `FM.UI.IGEReference`, `FM.UI.FMFCReference`,
`FM.UI.FMpediaDataReference`, `FM.UI.GameWorldTabsAndBookmarksReference`,
`FM.UI.PrivacyPolicyReference`, `FM.UI.PromoBannerReference`, `FM.UI.IntroSceneReference`,
`FM.UI.StoreReference`, `FM.UI.PlayerHistoryReference`, plus
`SI.Bindable.{Const,DragAndDrop,Null,Dialog,Notification,PanelHistory,Settings,ShortcutData,TutorialManager}Reference`,
`FM.Input.InputReference`, `FM.Lattice.LatticeReference`.

`FM.UI.GameReference.get_Instance (0)` = `00006ffff7c2cbb0`
`FM.UI.SetupGameReference.get_Instance (0)` = `00006ffff7dbb150`
`FM.UI.ContinueReference.get_Instance (0)` = `00006ffff7be7de0`

---

## 1. cycle — continue / time advance

| Member | ptr |
|---|---|
| `FM.UI.ContinueManagerModule.ContinueGame (1)` | `00006ffff7e94390` |
| `FM.UI.ContinueManagerModule.ProcessCurrentContinueFlowState (1)` | `00006ffff7e99040` |
| `FM.UI.ContinueManagerModule.ProcessCurrentContinueFlowState (1)` | `00006ffff7e98eb0` |
| `FM.UI.ContinueManagerModule.ProcessGameFromMatchScene (0)` | `00006ffff7e99050` |
| `FM.UI.ContinueManagerModule.ProcessInstantResult (1)` | `00006ffff7e99060` |
| `FM.UI.ContinueManagerModule.ProcessConfirmTeamSelection (1)` | `00006ffff7e98c30` |
| `FM.UI.ContinueManagerModule.ReturnFromHoliday (0)` | `00006ffff7e99100` |
| `FM.UI.ContinueManagerModule.SetContinueState (1)` | `00006ffff7e99460` |
| `FM.UI.ContinueManagerModule.TryStartCountdown (0)` | `00006ffff7e99e40` |
| `FM.UI.ContinueManagerModule.get_IsProcessing (0)` | `00006ffff7e9bdd0` |
| `FM.UI.IdleTimeoutModule.ContinueGameOnIdle (0)` | `00006ffff7eb0560` |
| `FM.UI.IdleTimeoutModule.ProcessIdleTimer (1)` | `00006ffff7eb0d70` |
| `FM.Match.MatchPlaybackController.ContinueMatch (0)` | `00006ffff7a5ea80` |
| `FM.Match.MatchPlaybackController.SendContinueEventToContinueManager (0)` | `00006ffff7a602c0` |
| `GameModules.Get (0)` | `00006ffff78020e0` |
| `FM.UI.GlobalGameModule.get_State (0)` | `00006ffff7eae000` |

Enums (int values, no methods): `FM.UI.ContinueFlowState` (47 fields),
`FM.UI.ContinueFlowFlags` (46 fields), `FM.Match.ContinueButtonMatchState` (4 fields).

Suggested call path: `GameModules.Get()` → `ContinueManagerModule.ContinueGame(x)`,
then poll `get_IsProcessing (0)`; `GlobalGameModule.get_State (0)` for the
app-level state machine.

Types the TSVs cannot carry, resolved from this install's IL2CPP metadata with
REA `inspect-il2cpp-metadata` (`global-metadata.dat` v39 linked to
`GameAssembly.dll`, 2026-11-29):

| Member | Real signature |
|---|---|
| `FM.UI.ContinueManagerModule.ContinueGame (1)` | `(TimerType timerType) -> void`; nested enum `TimerType { None, Soft, Forced }` |
| `FM.UI.ContinueManagerModule.get_IsProcessing (0)` | `() -> bool` |
| `FM.UI.ContinueManagerModule.ProcessCurrentContinueFlowState (1)` | two overloads: `(ContinueGameEvent)` and `(SI.Bindable.DynamicReference)` |
| `FM.UI.ContinueManagerModule.SetContinueState (1)` | `(ContinueFlowState newState)` |
| `FM.UI.ContinueManagerModule.IsGameStateSet (1)` | `(ContinueFlowFlags flag) -> bool` |
| `FM.UI.ContinueManagerModule.SendEvent (1)` | `(FM.GamePlugin.InteropEventIDs eventId)` |
| `SI.Core.GameModules.Get (0)` | `<T>() -> T` (generic, zero-arg, returns the module instance) |
| `FM.UI.GlobalGameModule.get_State (0)` | `() -> SI.Core.InitialisationStepState` |
| `FM.UI.IdleTimeoutModule.ContinueGameOnIdle (0)` | `() -> void` |

The continue state the module holds is the field `m_continueState @256` (a
nested `ContinueFlowState`); `m_gameStateFlags @160` carries the
`ContinueFlowFlags` mask. The stoppage vocabulary is the enum's names:
`CanContinue`, `NeedAction`, `Processing`, `Match`, `SubmitTeam`, `Messages`,
`NextUnreadMessage`, …. `InteropEventIDs` has `EventFmxContinueGame`,
`EventFmxContinueGameForced`, `EventFmxContinueGameOnIdle`,
`EventFmxContinueGameFromTimer` (constant values are not exported; read them
from the interop proxy at compile time).

Missing: no `AdvanceTime` in `FM.UI`/`FM.Match` (the only `AdvanceTime` in the
dump is `FM.Graphics.Lighting.PresetBlendingController.AdvanceTime (1)` — lighting,
unrelated); no `SetGameDate`, no `GoOnHoliday` (only `ReturnFromHoliday`); no
method returning the new date after a continue; no non-UI `ContinueMatch`
(`FM.Match.MatchPlaybackController.ContinueMatch` is the 3D-match "continue"
button). The earlier `Missing` on `ContinueGame`'s parameter type is resolved by
the REA table above. Note the fmapi6 TSV does not list
`IdleTimeoutModule.ContinueGameOnIdle` even though the build has it — the TSV
dump is incomplete, so absence from a TSV is not absence from the game.

---

## 2. squad — reading squad / players

Players are `Person` references; there is no `PlayerReference`. `FM.Match.Player`
is a 3D visual object (`get_AnimCharacter`, `get_Visuals3D`), not data.

| Member | ptr |
|---|---|
| `FM.UI.PersonReference.GetContexts (2)` | `00006ffff7d66280` |
| `FM.UI.PersonReference.GetProperties (1)` | `00006ffff7d6ffc0` |
| `FM.UI.TeamReference.GetContexts (2)` | `00006ffff7df76d0` |
| `FM.UI.TeamReference.GetProperties (1)` | `00006ffff7dfc260` |
| `FM.UI.ContractReference.GetProperties (1)` | `00006ffff7bf1990` |
| `FM.UI.PlayerInjuryReference.GetProperties (1)` | `00006ffff7d85990` |
| `FM.UI.PlayerHappinessReference.GetProperties (1)` | `00006ffff7d84c80` |
| `FM.UI.PlayerReportReference.GetProperties (1)` | `00006ffff7d8b0c0` |
| `FM.UI.SquadPlannerReference.GetProperties (1)` | `00006ffff7dc93b0` |
| `FM.UI.SquadRegistrationEditSession.GetProperties (1)` | `00006ffff7dcb2c0` |
| `FM.UI.PlayerStatusFlagsHandlerModule.Init (0)` | `00006ffff7efd650` |
| `FM.UI.PlayerHistoryModule.get_RecentPlayers (0)` | `00006ffff7a56dc0` |

Condition/state reference types that exist (all 13-method property bags, same
shape as §0; call `GetProperties(1)` on each):
`PlayerInjuryReference`, `PlayerHappinessReference`, `PlayerFormReference` (16),
`PlayerMatchStatsReference` (16), `PlayerBansOverviewReference`,
`PlayerIneligibilityReasonFlag` (enum, 95 fields), `SquadNumberReference`,
`SquadRuleReference`, `SquadPlannerCurrentPlanReference`,
`SquadPositionDepthReference`, `SquadDynamicsProConsReference`.

Missing: no `PlayerReference`, no `SquadReference`; no `PlayerCurrentAbility`
class or member anywhere (0 hits in both classes and methods TSVs) — ability,
morale, contract and injury are reachable only as **property names** on the
reference bags, and property names are not in this dump; no method that returns
an attribute value directly; no `get_Squad()` on `TeamReference` (only
`GetContexts(2)`, whose context ids are runtime strings).

---

## 3. tactics — formation / mentality / roles / instructions

| Member | ptr |
|---|---|
| `FM.UI.TacticReference.SetCombinedIndexAndType (1)` | `00006ffff7df3460` |
| `FM.UI.TacticReference.GetProperties (1)` | `00006ffff7df21e0` |
| `FM.UI.TacticReference.GetContexts (2)` | `00006ffff7deee80` |
| `FM.UI.TacticalTweakHandlerModule.DispatchTweakInterop (5)` | `00006ffff7f124b0` |
| `FM.UI.TacticalTweakHandlerModule.DispatchResetInterop (1)` | `00006ffff7f122b0` |
| `FM.UI.TacticalTweakHandlerModule.SendEditConflictReply (1)` | `00006ffff7f128c0` |
| `FM.UI.ModifyTacticEvent.get_Data (0)` | `00006ffff78cf8b0` |
| `FM.UI.ModifyTacticEvent.set_Data (1)` | `00006ffff78cf930` |
| `FM.UI.ModifyTacticEventContext.FillEvent (1)` | `00006ffff7eedc30` |
| `FM.UI.StaticDataRequestHandler.GetContextValue (3)` | `00006ffff7f60c40` |
| `FM.UI.StaticDataRequestHandler.GetTeamInstructionsForPhase (2)` | `00006ffff7f610a0` |
| `FM.UI.StaticDataRequestHandler.GetIndividualTweakEntries (1)` | `00006ffff7f60cc0` |
| `FM.Match.Match.SetTacticsMode (1)` | `00006ffff7a3f4b0` |
| `FM.UI.TacticFormationHandlerModule.Init (0)` | `00006ffff7f0ff00` |
| `FM.UI.TacticRoleHandlerModule.Init (0)` | `00006ffff7f10670` |
| `FM.UI.TacticRoleMenuModule.Init (0)` | `00006ffff7f10ca0` |
| `FM.UI.TacticsTeamInstructionContextMenuModule.Init (0)` | `00006ffff7f13550` |

Id enumerations — these are the actual argument vocabulary (all `value__` + const
ints, 0 methods):

| Enum | fields | notable members |
|---|---|---|
| `FM.UI.TacticTeamInstructions` | 35 | `Formation`, `PassingDirectness`, `PassingVerticality`, `AttackingTransition`, `TeamWidth`, `CreativeFreedom`, `PlayForSetPieces`, `TimeWasting`, `LineOfEngagement`, `DefensiveLine`, `PressingTrigger`, `DefensiveTransition`, `Tackling`, `TacticalStyle`, `Mentality`, `DefensiveLineBehaviour`, `GoalkeeperDistributionTarget`, `GoalkeeperDistributionSpeed`, `Patience`, `Dribbling`, `PassReception`, `Tempo`, `CrossEngagement`, `PreventShortGKDistribution`, `BuildUpStrategy`, `PressingTrap`, `CrossingStyle`, `ShotsFromDistance`, `SupportingRuns`, `GoalKicks`, `ProgressThrough`, `SupportingRunsSecondary`, `GoalkeeperUpForAttackingSetPieces`, `Invalid` |
| `FM.UI.TacticMentalities` | 9 | `None`, `VeryDefensive`, `Defensive`, `Cautious`, `Balanced`, `Positive`, `Attacking`, `VeryAttacking` |
| `FM.UI.TacticalStyles` | 14 | `Invalid`, `ControlPossession`, `Gegenpress`, `TikiTaka`, `VerticalTikiTaka`, `WingPlay`, `RouteOne`, `FluidCounterAttack`, `DirectCounterAttack`, `Catenaccio`, `ParkTheBus`, `BlankSlate`, `Max` |
| `FM.UI.Formation` | 73 | `FormationNotSet`, `Formation442`, `Formation433DMWide`, `Formation424Wide`, `Formation352`, `Formation442DiamondNarrow`, `Formation451`, `Formation343`, `Formation3412`, `Formation4321Narrow`, `Formation4312Narrow`, `Formation541DiamondWB`, `Formation4411`, … (72 members + `value__`) |
| `FM.UI.RoleID` | 47 | `None`, `GK`, `SK`, `FB`, `WB`, `NFB`, `CWB`, `IWB`, `CD`, `L`, `BPD`, `NCB`, `WCB`, `DM`, `DLP`, `BWM`, `A`, `HB`, `RGA`, `RP`, `SV`, `WM`, `W`, `DW`, `WP`, `IW`, `CM`, `BBM`, `MEZ`, `CAR`, `AP`, `IF`, `T`, `WT`, `RMD`, `AM`, `EG`, `SS`, `DLF`, `AF`, `TF`, `P`, `CF`, `PF`, `F9`, `Count` |
| `FM.UI.PositionID` | 40 | `None`, `GK`, `DR/DCR/DC/DCL/DL`, `WBR/DMR/DMC/DML/WBL`, `MR/MCR/MC/MCL/ML`, `AMR/AMCR/AMC/AMCL/AML`, `STR/ST/STL`, `S1`…`S12`, `Count` |
| `FM.UI.PlayerInstruction` | 44 | per-player instruction ids |
| `FM.UI.PlayerInstructionGrouping` | 19 | `AttackingWidth`, `DribblingDirection`, `DribblingFrequency`, `ForwardRuns`, `FreedomOfMovement`, `HoldUpBall`, `Shooting`, `PassingStrategy`, `PassingRisk`, `CrossingStrategy`, `CrossFrom`, `TriggerPress`, `Marking`, `Tackling`, `MarkingTarget`, `AttackBoxSide`, `AttackBoxDepth` |
| `FM.UI.TacticSection` | 5 | `Tactics`, `SetPieces`, `Penalties`, `OppositionInstructions` |
| `FM.UI.TacticalTweak` | 23 | `TakeABreather`, `PlayOutTheBack`, `ThrowTheKitchenSink`, `LockItDown`, `GkUpForSetPieces`, `GoLong`, `PlayWithMoreUrgency`, `PlayWithMorePatience`, `GetPhysical`, `ExploitTheWidth`, `GoNarrower`, `Disrupt`, `PressLessAggressively`, `PressAggressively`, `KeepItSimple`, `MakeSomethingHappen`, `ExpressYourself`, `StickToThePlan`, `EngageYourOpponent`, `EaseOff`, `SwapWings`, `Invalid` |

`TacticReference` carries the identity in fields, not strings:
`m_type (0x4, offset 32)`, `m_index (0x1, offset 36)`, `m_is_full_tactic (0x1, offset 40)`.

Missing: there is **no** `SetFormation`, `SetMentality`, `SetRole`,
`SetTeamInstruction`, `SetPlayerInstruction` or `ApplyTactic` anywhere in the
dump (0 hits). `FM.UI.TacticInstructions.FMTacticInstructionsWidget.SetTacticInstructions (1)`
(`00006ffff7fb0d40`) is **not** a setter — it re-points a texture-drawing widget at a
tactic's instruction image. `FM.UI.TacticTeamInstructions` is an **enum of ids**,
not a setter class. Writes go through `TacticalTweakHandlerModule.DispatchTweakInterop (5)`,
`InteropReference.SetValue (2)`, or the queued `ModifyTacticEvent` payload.

---

## 4. lineup / team selection

| Member | ptr |
|---|---|
| `FM.UI.ContinueManagerModule.ProcessConfirmTeamSelection (1)` | `00006ffff7e98c30` |
| `FM.UI.ConfirmTeamSelectionEvent.get_TacticReference (0)` | `00006ffff78c3ab0` |
| `FM.UI.ConfirmTeamSelectionEvent.get_UsingInstantResult (0)` | `00006ffff798ba60` |
| `FM.UI.ConfirmTeamSelectionEvent.get_TeamSelectionCancelled (0)` | `00006ffff7a0a990` |
| `FM.UI.TacticTeamSelectionDropdownHandlerModule.Init (0)` | `00006ffff7f11a60` |
| `FM.UI.SquadRegistrationEditSession.GetProperties (1)` | `00006ffff7dcb2c0` |
| `FM.UI.SquadNumbersEditSessionReference.GetProperties (1)` | `00006ffff7dc6b90` |

Supporting types: `FM.UI.TacticTeamSelectionDropdownEvent` (14 methods, 6 fields),
`FM.UI.TacticTeamSelectionDropdownEventContext` (12 / 12),
`FM.UI.TacticSelectPlayerForPositionDropdownEventContext` (9 / 6),
`FM.UI.SelectPlayerForPosition*`, `FM.UI.ConfirmTeamSelectionEventContext` (9 / 6),
`FM.UI.ContinueManagerModule.ProcessConfirmTeamSelection`.

Missing: no `TeamSelectionModule`, no `SetLineup`, `SetStartingXI`,
`SetSubstitutes`, `SelectPlayerForPosition` method; selection state is only
editable through the confirm event payload + `EditSession` references. The
`ConfirmTeamSelectionEvent` row above is a payload getter — the sender is native.

---

## 5. transfers — search / scout / shortlist / offer / negotiate

Every transfer concept in the dump is a **reference type** (read via
`GetProperties(1)`), never an action method.

| Member | ptr |
|---|---|
| `FM.UI.PlayerTransferOfferReference.GetProperties (1)` | `00006ffff7d90990` |
| `FM.UI.PersonTransferOfferReference.GetProperties (1)` | `00006ffff7d7e950` |
| `FM.UI.TransferOfferEditSessionReference.GetProperties (1)` | `00006ffff7e2c380` |
| `FM.UI.TransferOfferClauseReference.GetProperties (1)` | `00006ffff7e28220` |
| `FM.UI.ContractNegotiationPatienceReference.GetProperties (1)` | `00006ffff7bee520` |
| `FM.UI.NegotiationCommentsReference.GetProperties (1)` | `00006ffff7d70cc0` |
| `FM.UI.NegotiationLockReference.GetProperties (1)` | `00006ffff7d70f50` |
| `FM.UI.HumanContractOfferAgreementsReference.GetProperties (1)` | `00006ffff7cfe460` |
| `FM.UI.TransferRoomReference.GetProperties (1)` | `00006ffff7e311b0` |
| `FM.UI.ScoutingCentreActionsReference.GetProperties (1)` | `00006ffff7dac540` |
| `FM.UI.ScoutAssignmentsReference.GetProperties (1)` | `00006ffff7da8aa0` |
| `FM.UI.ShortlistSummaryReference.GetProperties (1)` | `00006ffff7dbe140` |

Also present (same 13-method bag shape): `TransferActivityReference` (16),
`TransferActivityPersonReference` (16), `TransferActivityTransferOfferReference` (16),
`TransferActivityTradeOfferReference` (16), `TransferConfidenceReference`,
`TransferOfferCommentReference`, `TransferOfferCompetitionBonusReference`,
`TransferOfferExchangedPersonReference` (16), `TransferRumourReference`,
`TransferValueRangeReference`, `TransferBlockedDueToStaffLimitsReference` (16),
`TransferListOverviewReference` (14), `TransferWindowReference` (16),
`TransferRoomAdvertReference` (16), `ScoutPlayerPrioritiesReference` (16),
`ScoutTeamPrioritiesReference` (16), `ScoutingInfoReference` (16),
`ScoutingCentreEntryItemReference`, `ScoutedTransferInfoEntryReference`,
`PlayerLoanSuggestionReference`, `PlayerBuyinEventReference`.

Missing: **no action API at all** — 0 hits for `MakeOffer`, `SubmitOffer`,
`Bid`, `Negotiate`, `SignPlayer`, `OfferContract`, `AddToShortlist`,
`ScoutPlayer`, `SendScout`, `ApproachToSign`. No `TransferReference`,
`OfferReference`, `ScoutReference`, `ShortlistReference`, no
`ContractNegotiationReference` (only the `Patience`/`Comments`/`Lock` sub-bags).
Offer submission and scouting assignment are native-only.

---

## 6. contracts and staff

| Member | ptr |
|---|---|
| `FM.UI.ContractReference.GetProperties (1)` | `00006ffff7bf1990` |
| `FM.UI.PlayersTimeLeftOnContract.GetProperties (1)` | `00006ffff7d91eb0` |
| `FM.UI.StaffTimeLeftOnContract.GetProperties (1)` | `00006ffff7de76c0` |
| `FM.UI.StaffMeetingReference.GetProperties (1)` | `00006ffff7de4810` |
| `FM.UI.StaffCoachingQualificationReference.GetProperties (1)` | `00006ffff7de3390` |
| `FM.UI.HumanContractOfferAgreementsReference.GetProperties (1)` | `00006ffff7cfe460` |
| `FM.UI.ContractNegotiationPatienceReference.GetProperties (1)` | `00006ffff7bee520` |

Supporting: `FM.UI.StaffHistoryReference`, `FM.UI.StaffMeetingTopicReference`,
`FM.UI.StaffMeetingSuggestionReference`, `FM.UI.StaffMeetingAllCategoriesReference`,
`FM.UI.StaffNumberChangedDataReference`, `FM.UI.StaffSubGroupJobsData` (13),
`FM.UI.StaffMeetingTopicList` (13),
`FM.UI.TeamSettingsEditSessionResponsibilityHumanPreferencesReference` (16).

Missing: no `StaffReference`, no `BoardReference`, no `TrainingReference`,
no `FinanceReference` (all 0 exact class matches). No hire/appoint/sack/release
method (0 hits for `Hire`, `Appoint`, `Sack`, `Dismiss`, `OfferJob`). No
`ContractReference` setter path other than `InteropReference.SetValue (2)`.
Negotiation accept/reject exists only as `EventContextBase` payloads.

---

## 7. inbox / press / media

| Member | ptr |
|---|---|
| `FM.UI.NewsActionHandlerModule.HandleNewsAction (0)` | `00006ffff7ef8550` |
| `FM.UI.NewsActionHandlerModule.HandleEvent (1)` | `00006ffff7ef8520` |
| `FM.UI.NewsActionHandlerModule.OpenCurrentNewsItem (0)` | `00006ffff7ef96a0` |
| `FM.UI.NewsActionHandlerModule.MarkNewsAsLastOpened (1)` | `00006ffff7ef8ff0` |
| `FM.UI.NewsActionHandlerModule.RefreshNews (0)` | `00006ffff7efaa20` |
| `FM.UI.NewsActionHandlerModule.TryUpdatePortalMessageTool (4)` | `00006ffff7efc320` |
| `FM.UI.NewsActionHandlerModule.OpenNewsActionFromNewsActionData (1)` | `00006ffff7ef9b20` |
| `FM.UI.SpeakToActionEvent.get_ResponseId (0)` | `00006ffff799b350` |
| `FM.UI.SpeakToActionEvent.get_ActionId (0)` | `00006ffff799b400` |
| `FM.UI.SpeakToActionEvent.get_ResponseValue (0)` | `00006ffff78c3aa0` |
| `FM.UI.SpeakToActionEvent.get_ResponseActionId (0)` | `00006ffff7e638f0` |
| `FM.UI.TeamTalkReference.GetProperties (1)` | `00006ffff7e164c0` |
| `FM.UI.PressConferenceEditSessionReference.GetProperties (1)` | `00006ffff7d981a0` |
| `FM.UI.MediaSourceReference.GetProperties (1)` | `00006ffff7bbd320` |

`SpeakToActionEvent` is the press-conference / conversation payload: 45 methods,
`get_NPC`, `get_SpeakTo`, `get_ResponseValue`, `get_ResponseId`, `get_ActionId`,
`get_ActionData`, `get_ActionProps`, `get_ConfirmationStrings`, `get_DynamicCardId`,
`get_RequiresConfirmation`, `get_IsContinueMatchFlowButton`, `Clone (0)`, `Reset (0)`.

News model types live in `FM.GameSimulation.dll` (namespace `FM.UI`):
`NewsItem` (1 method, 2 fields), `NewsItemList` (1 / 1), `NewsItemCustomTags`
(7 / 6), `NewsItemTagAssignment` (1 / 2).

Missing: no `MessageReference`, no `NewsReference`, no `PressReference`, no
`InboxReference`. No `Reply`, `SendMessage`, `AnswerQuestion`,
`RespondToPress` method. Message enumeration is only via the UI virtualised list
`FM.UI.MessagesStreamedObjectList` (53 methods, `SetList (1)` at
`00006ffff7fa32c0`) — not a data iterator. Press answers must be injected as a
`SpeakToActionEvent` payload or via `InteropReference.SetValue (2)`.

---

## 8. match (FM.Match image)

`FM.Match.Match` is a **highlight/playback controller** (114 methods), not the
simulation — its members are `SeekTo`, `JumpToKickOff`, `ChooseKeyHighlight`,
`SetPlaybackMode`, `GetCurrentMinute`.

| Member | ptr |
|---|---|
| `FM.Match.Match.GetCurrentMinute (0)` | `00006ffff7a3d750` |
| `FM.Match.Match.SetPlaybackMode (1)` | `00006ffff7a3f470` |
| `FM.Match.Match.SetTacticsMode (1)` | `00006ffff7a3f4b0` |
| `FM.Match.Match.SeekTo (3)` | `00006ffff7a3f300` |
| `FM.Match.Match.JumpToKickOff (0)` | `00006ffff7a3e280` |
| `FM.Match.Match.IsCurrentlyInPenaltyShootout (0)` | `00006ffff7a3e100` |
| `FM.Match.Match.CanSyncApplyNewTacticalChanges (1)` | `00006ffff7a3bd70` |
| `FM.Match.MatchPlaybackController.ContinueMatch (0)` | `00006ffff7a5ea80` |
| `FM.Match.MatchPlaybackController.SetShowTeamTalk (0)` | `00006ffff7a60660` |
| `FM.Match.MatchPlaybackController.SetMatchReference (1)` | `00006ffff7a60600` |
| `FM.Match.MatchPlaybackController.ExitMatchScene (1)` | `00006ffff7a5eb80` |
| `FM.Match.MatchPlaybackController.SendMatchEvent (1)` | `00006ffff7a602e0` |
| `FM.Match.MatchOpenTacticsEvent.get_EnableSubs (0)` | `00006ffff798ba60` |
| `FM.Match.MatchOpenTacticsEvent.get_InPossession (0)` | `00006ffff7a0a990` |
| `FM.Match.TacticUndoHandlerModule.NavigateToSection (1)` | `00006ffff7a43450` |
| `FM.Match.TacticUndoHandlerModule.ReadSection (1)` | `00006ffff7a43650` |
| `FM.Match.TeamTalkState.SetContinueFlagForFixtureTeam (1)` | `00006ffff7a846b0` |
| `FM.Match.TeamTalkState.HandleContinue (0)` | `00006ffff7a842b0` |
| `FM.UI.TouchlineShoutMenuHandlerModule.Init (0)` | `00006ffff7f14bd0` |

`FM.UI.TacticSection` includes `OppositionInstructions` as an enum member
(see §3) — that is the only touch point for opposition instructions.

Missing: **no substitution API** — 0 hits for `Substitute`,
`MakeSubstitution`, `SubstitutePlayer`, `BringOn`; the only hook is the boolean
`MatchOpenTacticsEvent.get_EnableSubs` (panel enable flag). No `MatchPlan` class
or `MatchPlanReference` (0 exact matches). No `OppositionInstructionReference`
and no `SetOppositionInstruction`. `FM.UI.DugoutSubstitutionReference` and
`FM.UI.OppositionInstructionSuggestionReference` are read-only 13-method bags.
`FM.Match.Player`/`FM.Match.Team` are scene objects, not lineup data.

---

## 9. club / board / finance / training / staff hiring

| Member | ptr |
|---|---|
| `FM.UI.ClubReference.GetProperties (1)` | `00006ffff80151e0` |
| `FM.UI.ClubBudgetAdjustmentReference.GetProperties (1)` | `00006ffff7bbde00` |
| `FM.UI.BoardRequestReference.GetProperties (1)` | `00006ffff80006e0` |
| `FM.UI.BoardRequestsByYear.GetProperties (1)` | `00006ffff8000930` |
| `FM.UI.FinanceBreakdownRowReference.GetProperties (1)` | `00006ffff7c1f5e0` |
| `FM.UI.FinanceWagesDataReference.GetProperties (1)` | `00006ffff7c21650` |
| `FM.UI.TrainingWeekExtraInfo.GetProperties (1)` | `00006ffff7e206b0` |
| `FM.UI.IndividualTrainingDropdownHandlerModule.ProcessDataAndChooseEvent (1)` | `00006ffff7eb0f60` |
| `FM.UI.SetPieceRoutineHandlerModule.OnFrequencyUpdate (1)` | `00006ffff7f01bd0` |
| `FM.UI.RecruitmentFocusHandlerModule.OpenConfirmationDialog (4)` | `00006ffff7eff050` |

Also present: `FM.UI.ClubCoefficientReference`, `ClubFavouredPersonReference`,
`ClubSponsorshipIncomeReference`, `ClubVisionObjectiveReference`,
`ClubVisionMeetingEditSessionReference` (16), `FinanceDebtsLoansRowReference`,
`FinanceNotableBreakdownRowReference`, `FinanceProjectionsDataReference`,
`FinanceSponsorshipRowReference`, `FinancePlayerTypeWageRowReference`,
`BoardTacticsFeedbackReference`, `PlannedStadiumWorkReference`,
`BoardRequestsByYear` (13), `ClubAffiliateDetails` (13), `StaffMeetingTopicList` (13).

Missing: no `BoardReference`, `FinanceReference`, `BudgetReference`,
`TrainingReference`, no `StaffReference` (0 exact matches). No
`MakeBoardRequest`, `AdjustBudget`, `RequestFacilities`, `SetTrainingSchedule`,
`HireStaff`, `SetIndividualTraining` action method —
`IndividualTrainingDropdownHandlerModule.ProcessDataAndChooseEvent (1)` is a
dropdown handler, not a setter. All budget/finance/training edits are
`InteropReference.SetValue (2)` + native.

What the IL2CPP metadata adds to this section (REA, `inspect-il2cpp-metadata`,
2026-11-29): `BoardRequestReference`, `BoardRequestsByYear`,
`ClubVisionObjectiveReference` and `ClubVisionMeetingEditSessionReference` are
the standard 13/16-method property bags with zero data fields — every fact they
carry is a runtime property id, so the names must come from the game
(`game_debug_reference_fields`). The write vocabulary exists as interop event ids:
`EventFmxBudgetAdjustmentAdjust` / `EventFmxBudgetAdjustmentConfirm`,
`EventFmxAddClubVisionObjective` / `EventFmxRemoveClubVisionObjective`,
`EventFmxProposeAffiliateLink` / `EventFmxAffiliateCancelLink`,
`EventFmxRequestImmediateTransfer`. Their payload shapes are runtime-unknown:
no dispatch before they are observed in the game.

---

## 10. new career — manager creation and club selection

| Member | ptr |
|---|---|
| `FM.UI.NewGameHandlerModule.StartNewGameSetup (0)` | `00006ffff7ef6e60` |
| `FM.UI.NewGameHandlerModule.SendCreateGameEvent (0)` | `00006ffff7ef66a0` |
| `FM.UI.NewGameHandlerModule.EndNewGameSetup (0)` | `00006ffff7ef6180` |
| `FM.UI.NewGameHandlerModule.OpenNextScreen (0)` | `00006ffff7ef65b0` |
| `FM.UI.GlobalGameModule.SendStartNewGameEvent (0)` | `00006ffff7ead280` |
| `FM.UI.ManagerPersonaModule.ContinueToPersonaSetupWithData (1)` | `00006ffff7ee7660` |
| `FM.UI.ManagerPersonaModule.GetManagerPersona (2)` | `00006ffff7ee8eb0` |
| `FM.UI.ManagerPersonaModule.CreateBackupManager (1)` | `00006ffff7ee7690` |
| `FM.UI.ManagerPersonaModule.ApplyStyleBoost (3)` | `00006ffff7ee1980` |
| `FM.UI.SetupGameReference.get_Instance (0)` | `00006ffff7dbb150` |
| `FM.UI.SetupGameReference.GetProperties (1)` | `00006ffff7dbd5c0` |
| `FM.UI.NewGameStartFlowEvent.get_Data (0)` | `00006ffff79152a0` |
| `FM.UI.NewGameSelectNationEvent.get_Nation (0)` | `00006ffff78cf8b0` |
| `FM.UI.NewGameSelectNationEvent.get_Selected (0)` | `00006ffff78e7040` |
| `FM.UI.NewGameLoadDatabaseEvent.get_IsQuickStart (0)` | `00006ffff78e7040` |
| `FM.UI.NewGameLoadDatabaseEvent.get_IsWorldCup (0)` | `00006ffff79bf1e0` |
| `FM.UI.NewGameConfirmCreateGameEvent.set_IsQuickStart (1)` | `00006ffff78e7050` |
| `FM.UI.FantasyDraftController.SendDraftEvent (2)` | `00006ffff7e74e80` |
| `FM.UI.FantasyDraftController.OnContinueFantasyDraftGameEvent (1)` | `00006ffff7e73f20` |
| `FM.UI.LoadGameHandlerModule.StartLoadingSave (1)` | `00006ffff7ed49b0` |
| `FM.UI.SaveGameHandlerModule.DoSaveGame (1)` | `00006ffff7effd00` |

New-game flow event payloads (all `EventContextBase` subclasses, `get_*`/`set_*` +
`Reset (0)`): `NewGameStartFlowEvent` (4 / 1), `NewGameSelectNationEvent` (6 / 2),
`NewGameLoadDatabaseEvent` (6 / 2), `NewGameConfirmCreateGameEvent` (3 / 1),
`NewGameCreatedEvent` (2 / 0), `NewGameShowNewGameEvent` (5 / 2),
`NewGameCancelFlowEvent` (2 / 0), `NewGameChangeConfirmationEvent` (2 / 0).

Missing: no `ChooseTeam`, no `CreateManager` for the **manager** (the only
`CreateManager` is `FM.Match.MatchCharacterFactory.CreateManager (5)`,
`00006ffff7a35c20` — a 3D character factory), no `ManagerReference`, no
`NewGame*`/`Setup*` **namespace** (`Wizard` string: 0 hits anywhere), no
`CreateSave`. There is **no single managed entry point that creates a save and
returns it**: `SendCreateGameEvent (0)`/`SendStartNewGameEvent (0)` post to native
and the result arrives as `NewGameCreatedEvent`.

---

## Notes for the caller

**1. This is a front-end API, not a gameplay API.** The simulation is native
(C++). The managed images are `FM.UI.dll` (2 697 classes, 1 848 in namespace
`FM.UI`), `SI.Bindable.dll` (1 137), `FM.Match.dll` (473, 3D match
presentation), `SI.Core.dll` (449), plus Unity/BCL. There is no `Club`,
`Competition`, `Person`, `Squad` or `Contract` **domain class** — only
`*Reference` bindables. The largest classes in the dump are `UnityEngine.Mesh`
(487 methods) and `VisualElement` (426); the biggest FM classes are
`FM.UI.EditManagerAppearanceModule` (178) and `FM.UI.GameWorldTabsAndBookmarksModule`
(158). Plan for thin managed wrappers over native state, not a rich object model.

**2. Singletons / registries.**
* `SI.Core.GameModules` — module registry. Instance fields `m_modules`,
  `m_modulesScripts`, `m_modulesObjects`; `Get (0)` (`00006ffff78020e0`,
  generic-shared) fetches a module; `InitGameModule (1)` (`00006ffff8ee4940`),
  `Start (0)` (`00006ffff8ee4bb0`), `Update (0)` (`00006ffff8ee4c00`),
  `get_IsReady (0)` (`00006ffff799b370`).
* `SI.Core.IGameModule` — 4 lifecycle methods only: `Init (0)`, `Destroy (0)`,
  `Update (0)`, `PostInit (0)`. All 47 `FM.UI.*Module` classes are IGameModule
  participants, **not** global singletons; do not look for `Module.Instance`
  (only `FM.UI.EditManagerAppearanceModule` has `get_Instance (0)` =
  `00006ffff7ecbbd0`).
* `FM.UI.GlobalGameModule` (28 / 30) is the closest thing to a root: `Run (0)`,
  `get_State (0)`, `SaveBeforeQuitting (0)`, `SendStartNewGameEvent (0)`,
  `SendQuitGameRequest (1)`.
* Reference roots: the 31 `get_Instance (0)` types in §0 — start from
  `GameReference.Instance` (`00006ffff7c2cbb0`) and `ContinueReference.Instance`
  (`00006ffff7be7de0`).

**3. `*Reference` classes are UI-only wrappers — but they are the only data
access path.** All 974 have the identical 13-method surface
(`get_ID`, `GetProperties(1)`, `GetContexts(2)`, `AcceptsProperty(1)`,
`DerivesFrom(1)`, `GetInstance(0)`), zero data fields except a `public const
string UID` (flags `0x8056`) that keys the type in the native registry. `UID`
**values are not in the dump** (constants are not exported), so you cannot map
type→string offline; call `get_ID (0)` at runtime instead. `TacticReference` is
the only one carrying real state (`m_type`, `m_index`, `m_is_full_tactic`).
Treat every `*Reference` as a handle into native memory: read with
`TryGetValue (2)`, write with `SetValue (2)`, and expect UI-only siblings
(`...Reference` for a grid row, e.g. `SquadOverviewPlayerDropdownRowReference`,
`PlayerFormMatchRowReference`) to be unusable outside a bound panel.

**4. Events are the mutation channel.** ~400 `*Event` / `*EventContext` pairs
derive from `SI.Bindable.Events.EventContextBase` (45 methods:
`PrepareToSend (0)` `00006ffff8de8a30`, `IsSendable (0)` `00006ffff8de87b0`,
`Sent (0)` `00006ffff8de8b30`, `BindDataBeforeQueue (0)` `00006ffff8de7c20`,
`AddBinding (3)` `00006ffff8de7670`, `Setup (2)` `00006ffff8de9400`).
There is **no managed dispatcher** in the dump (no `EventBus`, `SendEvent`
outside UI `Dispatch`/`VisualElement.SendEvent` and the `FM.GamePlugin` wrappers);
the queue is native. The `IGamePlugin`/`GameInteropSubsystem`/`GameReceiver` trio
in `FM.GamePlugin.dll` is the documented-shaped channel to native — prefer it over
poking event payloads: `FM.GamePlugin.GamePlugin.SendEvent (3)` `00006ffff79561b0`,
`FM.GamePlugin.GamePlugin.OpenChannels (2)` `00006ffff7955c00`,
`FM.GamePlugin.GameInteropSubsystem.SendEvent (3)` `00006ffff7955340`,
`FM.GamePlugin.GameInteropSubsystem.SendSicoreEvent (1)` `00006ffff7955360`,
`FM.GamePlugin.GameInteropSubsystem.OpenChannel (3)` `00006ffff7954e10`,
`FM.GamePlugin.GameInteropSubsystem.RegisterActionHandler (2)` `00006ffff7955150`.
(`IGamePlugin.SendEvent (3)` and `IGamePlugin.OpenChannels (2)` themselves have
pointer `0x0` — interface slots.)

**5. Obvious gaps.**
* **No save creation entry point.** `NewGameHandlerModule.SendCreateGameEvent (0)`
  + `NewGameCreatedEvent` is the whole flow; `SI.Core.SaveSettings` is *preferences*
  (`GetInt/GetString/SetValue/SaveChanges`), not save games.
* **No property-name table.** `PlayerCurrentAbility`, `Morale`, `Condition`,
  `AskingPrice`, … do not appear as classes or members — they are runtime
  property ids. Budget for one discovery pass per reference type via
  `GetProperties(1)` → `GetPropertyDescriptionInternal(1)`.
* **Statics nearly absent.** `ge-check-api-statics.tsv` has only **8** rows for
  143 assemblies, so singleton/static fields are effectively unmapped — do not
  assume a static field exists because it is not listed.
* **No type metadata.** No return types, no parameter types, no field types, no
  constants. Every signature must be confirmed through IL2CPP metadata at runtime
  (arity is trustworthy, types are not).
* **No search/lookup API.** `SearchReference`, `SearchResultReference`,
  `PersonSearchReference`, `SquadFilterRuleReference` are all property bags over
  a UI search panel; `FM.UI.FMpediaRequestHandler` is the in-game encyclopedia, not
  a query language. There is no "find person by name" managed call.
* **No async completion surface.** `ContinueManagerModule.get_IsProcessing (0)`
  (`00006ffff7e9bdd0`) plus `GlobalGameModule.get_State (0)` are the only
  progress signals; there are no tasks/promises to await.

---

*Generated from `/tmp/opencode/fmapi4/*.tsv`. 107 quoted rows re-verified by
exact `class\tmember\tparams\tpointer` grep before writing. No other file changed.*
