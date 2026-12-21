import type { UnlistenFn } from "@tauri-apps/api/event";
import type { Language } from "@/lib/i18n";
import type { DateStyle, ThemeMode, TimeStyle, WagePeriod } from "@/lib/theme";
import { mockInvoke, subscribeMockEvent } from "@/lib/mock-ipc";
import {
  subscribeTauriChatEvent,
  subscribeTauriImportProgress,
  tauriCall,
} from "@/lib/tauri-adapter";

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

function scoutrArtOrigin(): string {
  if (typeof navigator !== "undefined" && /win/i.test(navigator.platform || navigator.userAgent)) {
    return "http://scoutr-art.localhost";
  }
  return "scoutr-art://localhost";
}

export function playerPortraitUrl(uniqueId: number | null | undefined): string | null {
  if (!uniqueId || !isTauriRuntime()) return null;
  return `${scoutrArtOrigin()}/person/${uniqueId}`;
}

export function clubBadgeUrl(uniqueId: number | null | undefined): string | null {
  if (!uniqueId || !isTauriRuntime()) return null;
  return `${scoutrArtOrigin()}/club/${uniqueId}`;
}

export function competitionBadgeUrl(databaseId: number | null | undefined): string | null {
  if (!databaseId || !isTauriRuntime()) return null;
  return `${scoutrArtOrigin()}/competition/${databaseId}`;
}

export type ViewId =
  | "home"
  | "squad"
  | "fixtures"
  | "players"
  | "staff"
  | "clubs"
  | "compare"
  | "manage"
  | "saves"
  | "tables"
  | "newgens"
  | "settings";

export interface ChatPreferencesDto {
  agent: string;
  customCommand: string;
  open: boolean;
  width: number;
  proposals: boolean;
  claudeLogin: "subscription" | "api_key";
  piLocal: boolean;
  choices: Record<string, Record<string, string>>;
}

export interface PreferencesDto {
  dateStyle: DateStyle;
  timeStyle: TimeStyle;
  zone: "local" | "utc";
  seconds: boolean;
  importTime: "relative" | "exact";
  autoImport: boolean;
  currencyCode: string;
  moneyScale: number;
  wagePeriod: WagePeriod;
  theme: ThemeMode;
  uiScale: number;
  bridgeAddr: string;
  fogOfWar: boolean;
  language: Language;
  autoPollLive: boolean;
  playerColumns: string[];
  graphicsFolders: string[];
  chat: ChatPreferencesDto;
}

export interface SaveItemDto {
  id: string;
  path: string;
  fileName: string;
  careerKey: string;
  careerName: string;
  managerName: string;
  clubName: string;
  clubUid: number | null;
  clubUniqueId: number | null;
  gameDate: string;
  modifiedAt: number;
  sizeBytes: number;
  snapshotId: number | null;
  importedAt: number | null;
  isStale: boolean;
  isLastPlayed: boolean;
  gameVersion: string;
}

export interface CareerGroupDto {
  careerKey: string;
  careerName: string;
  clubName: string;
  clubUniqueId: number | null;
  latestGameDate: string;
  isLastPlayed: boolean;
  saves: SaveItemDto[];
}

export interface ImportProgressEvent {
  savePath: string;
  stage: "starting" | "reading" | "indexing" | "done" | "error";
  tableName?: string;
  completedTables: number;
  totalTables: number;
  percent: number;
  snapshotId?: number;
  message?: string;
}

export interface AppBootstrapDto {
  appVersion: string;
  catalogPath: string;
  snapshotCount: number;
  preferences: PreferencesDto;
  saves: SaveItemDto[];
  careers: CareerGroupDto[];
  activeSavePath: string | null;
  activeSnapshotId: number | null;
  liveStatus: ManageLiveProbeDto;
  chatAgents: ChatAgentStatusDto[];
}

export interface SaveBackupDto {
  id: string;
  path: string;
  fileName: string;
  createdAt: number;
  sizeBytes: number;
  label: string | null;
}

export interface CatalogPruneResultDto {
  removedSnapshots: number;
  reclaimedBytes: number;
}

export interface DashboardNextMatchDto {
  date: string;
  competition: string;
  competitionDbId: number | null;
  opponentName: string;
  opponentClubUid: number | null;
  opponentClubUniqueId: number | null;
  venue: "home" | "away" | "neutral";
  daysUntil: number;
}

export interface DashboardContractAlertDto {
  playerUid: number;
  uniqueId: number | null;
  name: string;
  position: string;
  age: number | null;
  expiresOn: string;
  wage: number | null;
}

export interface DashboardInjuryDto {
  playerUid: number;
  uniqueId: number | null;
  name: string;
  position: string;
  injury: string;
  returnEstimate: string;
}

export interface DashboardDto {
  clubName: string;
  clubUid: number | null;
  clubUniqueId: number | null;
  managerName: string;
  gameDate: string;
  leaguePosition: number | null;
  leagueName: string | null;
  points: number | null;
  played: number | null;
  goalDifference: number | null;
  form: ("W" | "D" | "L")[];
  transferBudget: number | null;
  wageBudget: number | null;
  wageSpend: number | null;
  balance: number | null;
  squadCount: number;
  averageAge: number;
  averageCa: number | null;
  nextMatch: DashboardNextMatchDto | null;
  expiringContracts: DashboardContractAlertDto[];
  injuries: DashboardInjuryDto[];
  shortlistCount: number;
  unreadInboxCount: number;
}

export interface PlayersQueryParams {
  snapshotId: number;
  search?: string;
  club?: string;
  position?: string;
  nationality?: string;
  minAge?: number;
  maxAge?: number;
  minCa?: number;
  maxCa?: number;
  minPa?: number;
  maxPa?: number;
  maxWage?: number;
  maxValue?: number;
  shortlistedOnly?: boolean;
  myClubOnly?: boolean;
  sortBy?: string;
  sortDir?: "asc" | "desc";
  offset?: number;
  limit?: number;
}

export interface PlayerRowDto {
  uid: number;
  ordinal: number;
  uniqueId: number | null;
  name: string;
  clubUid: number | null;
  clubUniqueId: number | null;
  clubName: string;
  position: string;
  nationality: string;
  age: number;
  ca: number | null;
  pa: number | null;
  value: number | null;
  estValue: number | null;
  wage: number | null;
  contractEnd: string | null;
  bestRole: string | null;
  bestRoleScore: number | null;
  isMyClub: boolean;
  isShortlisted: boolean;
}

export interface PlayersQueryResultDto {
  total: number;
  rows: PlayerRowDto[];
  managedClubUid: number | null;
}

export interface RoleSuitabilityDto {
  role: string;
  duty: string;
  score: number;
  position: string;
}

export interface PlayerProfileDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  fullName: string;
  clubUid: number | null;
  clubUniqueId: number | null;
  clubName: string;
  nationality: string;
  secondNationality: string | null;
  age: number;
  birthDate: string | null;
  heightCm: number | null;
  weightKg: number | null;
  positions: string[];
  preferredFoot: string;
  leftFoot: number;
  rightFoot: number;
  ca: number | null;
  pa: number | null;
  reputation: number | null;
  personality: string | null;
  value: number | null;
  wage: number | null;
  contractStart: string | null;
  contractEnd: string | null;
  releaseClause: number | null;
  isShortlisted: boolean;
  isMyClub: boolean;
  note: string;
  roles: RoleSuitabilityDto[];
  attributes: {
    technical: Record<string, number>;
    mental: Record<string, number>;
    physical: Record<string, number>;
    goalkeeping: Record<string, number>;
    setPieces: Record<string, number>;
    hidden?: Record<string, number>;
  };
  traits: string[];
  allFields: Record<string, unknown>;
}

export interface PlayerSeasonHistoryRowDto {
  season: string;
  clubName: string;
  competitionType: "league" | "cup" | "continental" | "international" | "friendly";
  appearances: number | null;
  subAppearances: number | null;
  goals: number | null;
  assists: number | null;
  avgRating: number | null;
}

export interface PlayerHistoryDto {
  available: boolean;
  rows: PlayerSeasonHistoryRowDto[];
}

export interface PlayerProgressionPointDto {
  snapshotId: number;
  gameDate: string;
  ca: number | null;
  pa: number | null;
  value: number | null;
  keyAttributes: Record<string, number>;
}

export interface PlayerProgressionDto {
  points: PlayerProgressionPointDto[];
}

export interface PlayerEditPatchDto {
  savePath: string;
  playerUid: number;
  ca?: number;
  pa?: number;
  attributes?: Record<string, number>;
  contractEnd?: string;
  wage?: number;
  morale?: number;
  condition?: number;
  sharpness?: number;
  healInjury?: boolean;
}

export interface SavedFilterDto {
  id: string;
  name: string;
  kind: "players" | "clubs" | "staff";
  params: Record<string, unknown>;
  createdAt: number;
}

export interface ClubsQueryParams {
  snapshotId: number;
  search?: string;
  nation?: string;
  sortBy?: string;
  sortDir?: "asc" | "desc";
  offset?: number;
  limit?: number;
}

export interface ClubRowDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  shortName: string;
  nation: string;
  reputation: number | null;
  balance: number | null;
  transferBudget: number | null;
  wageBudget: number | null;
  stadiumName: string | null;
  stadiumCapacity: number | null;
}

export interface ClubsQueryResultDto {
  total: number;
  rows: ClubRowDto[];
}

export interface ClubProfileDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  shortName: string;
  nation: string;
  reputation: number | null;
  finances: {
    balance: number | null;
    transferBudget: number | null;
    wageBudget: number | null;
    monthlyIncome: number | null;
    monthlyExpense: number | null;
  };
  facilities: {
    training: number | null;
    youth: number | null;
    juniorCoaching: number | null;
    youthRecruitment: number | null;
    corporate: number | null;
  };
  stadiums: { name: string; capacity: number | null; owned: boolean }[];
  sponsorships: { name: string; annualValue: number | null; expiresOn: string | null }[];
  affiliates: { clubName: string; relationship: string }[];
  staff: { uid: number; name: string; job: string; ca: number | null }[];
  note: string;
}

export interface StaffQueryParams {
  snapshotId: number;
  search?: string;
  club?: string;
  job?: string;
  sortBy?: string;
  sortDir?: "asc" | "desc";
  offset?: number;
  limit?: number;
}

export interface StaffRowDto {
  uid: number;
  ordinal: number;
  uniqueId: number | null;
  name: string;
  clubUid: number | null;
  clubName: string;
  job: string;
  nationality: string;
  age: number | null;
  ca: number | null;
  pa: number | null;
  wage: number | null;
  contractEnd: string | null;
}

export interface StaffQueryResultDto {
  total: number;
  rows: StaffRowDto[];
}

export interface StaffProfileDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  clubName: string;
  job: string;
  nationality: string;
  age: number | null;
  ca: number | null;
  pa: number | null;
  contract: {
    wage: number | null;
    contractEnd: string | null;
    role: string;
  };
  sections: Record<string, Record<string, unknown>>;
}

export interface SquadPlayerDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  position: string;
  positions: string[];
  age: number;
  ca: number | null;
  pa: number | null;
  condition: number | null;
  sharpness: number | null;
  morale: string | null;
  fatigue: number | null;
  injury: string | null;
  wage: number | null;
  contractEnd: string | null;
  bestRole: string | null;
  bestRoleScore: number | null;
  squadUnit: "senior" | "reserve" | "youth";
}

export interface SquadDto {
  clubUid: number;
  clubUniqueId: number | null;
  clubName: string;
  formation: string;
  players: SquadPlayerDto[];
}

export interface BestXiSlotDto {
  slot: string;
  role: string;
  x: number;
  y: number;
  player: SquadPlayerDto | null;
  suitability: number;
}

export interface SquadBestXiDto {
  formation: string;
  averageScore: number;
  starters: BestXiSlotDto[];
  bench: SquadPlayerDto[];
}

export interface SquadBulkPresetDto {
  id: string;
  name: string;
  description: string;
  category: "fitness" | "morale" | "medical" | "contracts";
  destructive: boolean;
}

export interface FixtureRowDto {
  id: string;
  date: string;
  competition: string;
  competitionDbId: number | null;
  homeClub: string;
  homeClubUid: number | null;
  homeClubUniqueId: number | null;
  awayClub: string;
  awayClubUid: number | null;
  awayClubUniqueId: number | null;
  homeGoals: number | null;
  awayGoals: number | null;
  played: boolean;
  isManagedHome: boolean;
  result: "W" | "D" | "L" | null;
}

export interface FixturesDto {
  clubName: string;
  upcoming: FixtureRowDto[];
  recent: FixtureRowDto[];
}

export interface CompareChangeDto {
  entityKind: "player" | "club" | "staff" | "other";
  uid: number;
  uniqueId: number | null;
  name: string;
  field: string;
  before: string;
  after: string;
  delta: number | null;
}

export interface CompareSnapshotsDto {
  leftSnapshotId: number;
  rightSnapshotId: number;
  leftDate: string;
  rightDate: string;
  totalChanges: number;
  changes: CompareChangeDto[];
}

export interface CatalogTableSummaryDto {
  name: string;
  rowCount: number;
  compressedBytes: number;
  columns: string[];
}

export interface TableReadResultDto {
  tableName: string;
  totalRows: number;
  offset?: number;
  columns: string[];
  rows: Record<string, unknown>[];
}

export interface NewGenRowDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  clubName: string;
  nationality: string;
  position: string;
  age: number;
  ca: number | null;
  pa: number | null;
  intakeYear: number | null;
  personality: string | null;
  hasFace: boolean;
}

export interface NewGensDto {
  total: number;
  rows: NewGenRowDto[];
}

export interface ManageLiveBlockerDto {
  id: string;
  kind: string;
  title: string;
  detail: string;
}

export interface ManageLiveProbeDto {
  connected: boolean;
  bridgeAddr: string;
  gameVersion: string | null;
  inGameDate: string | null;
  clubName: string | null;
  inLiveMatch: boolean;
  screenName: string | null;
  blockers: ManageLiveBlockerDto[];
  probedAt: number;
}

export interface ManageToolParamDto {
  name: string;
  type: "string" | "number" | "boolean" | "enum" | "json";
  required: boolean;
  description: string;
  enumValues?: string[];
  defaultValue?: unknown;
}

export interface ManageToolDto {
  name: string;
  title: string;
  category: string;
  description: string;
  mutating: boolean;
  requiresLive: boolean;
  params: ManageToolParamDto[];
}

export interface ManageActionResultDto {
  ok: boolean;
  tool: string;
  preview: boolean;
  summary: string;
  payload: unknown;
  error?: string;
}

export interface ManageDoctorCheckDto {
  name: string;
  status: "ok" | "warn" | "error";
  detail: string;
}

export interface ManageDoctorDto {
  healthy: boolean;
  checks: ManageDoctorCheckDto[];
}

export type ChatAgentId = "opencode" | "claude" | "codex" | "gemini" | "pi" | "custom";

export interface ChatAgentStatusDto {
  id: ChatAgentId;
  name: string;
  command: string;
  available: boolean;
  version: string | null;
  note: string | null;
}

export interface ChatConfigOptionValueDto {
  id: string;
  label: string;
  provider?: string;
  description?: string;
  contextWindow?: number;
  reasoning?: boolean;
}

export interface ChatConfigOptionDto {
  id: string;
  category: "model" | "effort" | "speed" | "other";
  label: string;
  currentValue: string;
  options: ChatConfigOptionValueDto[];
}

export interface ChatToolCallDto {
  id: string;
  tool: string;
  title: string;
  detail: string;
  state: "running" | "done" | "failed";
}

export interface ChatProposalDto {
  tool: string;
  summary: string;
  arguments: Record<string, unknown>;
}

export interface ChatPermissionOptionDto {
  id: string;
  name: string;
  kind: "allow_once" | "allow_always" | "reject_once" | "reject_always";
}

export interface ChatPermissionDto {
  requestId: string;
  tool: string;
  title: string;
  detail: string;
  options: ChatPermissionOptionDto[];
  answer: { name: string; allowed: boolean } | "cancelled" | null;
}

export type ChatEntryDto =
  | { id: string; kind: "question"; text: string; createdAt?: number }
  | { id: string; kind: "thought"; text: string; streaming?: boolean }
  | { id: string; kind: "tools"; calls: ChatToolCallDto[] }
  | { id: string; kind: "answer"; text: string; streaming?: boolean }
  | { id: string; kind: "proposal"; callId: string; proposal: ChatProposalDto }
  | { id: string; kind: "permission"; permission: ChatPermissionDto }
  | {
      id: string;
      kind: "foreign";
      callId: string;
      title: string;
      state: "attempted" | "blocked" | "ran";
    }
  | { id: string; kind: "error"; text: string };

export interface ChatUsageDto {
  used: number;
  size: number;
}

export interface ChatConversationSummaryDto {
  id: string;
  title: string;
  agent: ChatAgentId;
  careerKey: string | null;
  updatedAt: number;
  messageCount: number;
}

export interface ChatSessionDto {
  conversationId: string;
  title: string;
  agent: ChatAgentId;
  sessionId: string | null;
  readOnly: boolean;
  proposalsEnabled: boolean;
  fogOfWar: boolean;
  configOptions: ChatConfigOptionDto[];
  availableCommands: string[];
  entries: ChatEntryDto[];
  usage: ChatUsageDto;
}

export type ChatStreamEvent =
  | { type: "session_ready"; session: ChatSessionDto }
  | { type: "config_options"; options: ChatConfigOptionDto[] }
  | { type: "entry_upsert"; entry: ChatEntryDto }
  | { type: "text_delta"; entryId: string; kind: "thought" | "answer"; delta: string }
  | { type: "tool_update"; entryId: string; call: ChatToolCallDto }
  | { type: "status"; status: "off" | "starting" | "ready" | "answering" | "failed" | "no_login"; error?: string }
  | { type: "usage"; usage: ChatUsageDto }
  | { type: "turn_end"; reason: "done" | "cancelled" | "refused" | "out_of_tokens" | "error"; error?: string };

export interface ChatContextPayload {
  savePath?: string | null;
  snapshotId?: number | null;
  clubName?: string | null;
  gameDate?: string | null;
  activeView?: ViewId;
  selectedPlayerUid?: number | null;
  selectedClubUid?: number | null;
  selectedStaffUid?: number | null;
  attachedLabels?: string[];
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauriRuntime()) {
    return tauriCall<T>(cmd, args);
  }
  return mockInvoke<T>(cmd, args);
}

export const ipc = {
  appBootstrap: () => call<AppBootstrapDto>("app_bootstrap"),
  preferencesGet: () => call<PreferencesDto>("preferences_get"),
  preferencesSave: (preferences: PreferencesDto) =>
    call<PreferencesDto>("preferences_save", { preferences }),
  graphicsRescan: () => call<{ scannedPacks: number; totalAssets: number }>("graphics_rescan"),

  savesScan: () => call<{ saves: SaveItemDto[]; careers: CareerGroupDto[] }>("saves_scan"),
  savesChooseFolder: () =>
    call<{ folder: string | null; saves: SaveItemDto[]; careers: CareerGroupDto[] }>(
      "saves_choose_folder"
    ),
  saveImportStart: (savePath: string) =>
    call<{ started: boolean; snapshotId?: number }>("save_import_start", { savePath }),
  saveRemoveToTrash: (savePath: string) =>
    call<{ removed: boolean }>("save_remove_to_trash", { savePath }),
  saveBackupsList: (savePath: string) =>
    call<SaveBackupDto[]>("save_backups_list", { savePath }),
  saveBackupCreate: (savePath: string, label?: string) =>
    call<SaveBackupDto>("save_backup_create", { savePath, label }),
  saveBackupRestore: (savePath: string, backupPath: string) =>
    call<{ restored: boolean }>("save_backup_restore", { savePath, backupPath }),
  catalogPrune: (keepPerCareer?: number) =>
    call<CatalogPruneResultDto>("catalog_prune", { keepPerCareer }),

  dashboardRead: (snapshotId: number, savePath?: string | null) =>
    call<DashboardDto>("dashboard_read", { snapshotId, savePath }),

  playersQuery: (params: PlayersQueryParams) =>
    call<PlayersQueryResultDto>("players_query", { params }),
  playerProfileGet: (snapshotId: number, uid: number) =>
    call<PlayerProfileDto>("player_profile_get", { snapshotId, uid }),
  playerHistoryGet: (snapshotId: number, uid: number) =>
    call<PlayerHistoryDto>("player_history_get", { snapshotId, uid }),
  playerProgressionGet: (careerKey: string, uid: number) =>
    call<PlayerProgressionDto>("player_progression_get", { careerKey, uid }),
  playerNoteSave: (careerKey: string, uid: number, note: string) =>
    call<{ saved: boolean }>("player_note_save", { careerKey, uid, note }),
  playerShortlistToggle: (careerKey: string, uid: number) =>
    call<{ shortlisted: boolean }>("player_shortlist_toggle", { careerKey, uid }),
  playerEditApply: (patch: PlayerEditPatchDto) =>
    call<{ applied: boolean; backupPath?: string }>("player_edit_apply", { patch }),
  playersExportCsv: (params: PlayersQueryParams) =>
    call<{ path: string; rowCount: number }>("players_export_csv", { params }),

  savedFiltersList: (kind?: "players" | "clubs" | "staff") =>
    call<SavedFilterDto[]>("saved_filters_list", { kind }),
  savedFilterSave: (filter: Omit<SavedFilterDto, "id" | "createdAt"> & { id?: string }) =>
    call<SavedFilterDto>("saved_filter_save", { filter }),
  savedFilterDelete: (id: string) =>
    call<{ deleted: boolean }>("saved_filter_delete", { id }),

  clubsQuery: (params: ClubsQueryParams) =>
    call<ClubsQueryResultDto>("clubs_query", { params }),
  clubProfileGet: (snapshotId: number, uid: number) =>
    call<ClubProfileDto>("club_profile_get", { snapshotId, uid }),
  clubNoteSave: (careerKey: string, uid: number, note: string) =>
    call<{ saved: boolean }>("club_note_save", { careerKey, uid, note }),

  staffQuery: (params: StaffQueryParams) =>
    call<StaffQueryResultDto>("staff_query", { params }),
  staffProfileGet: (snapshotId: number, uid: number) =>
    call<StaffProfileDto>("staff_profile_get", { snapshotId, uid }),

  squadRead: (snapshotId: number, clubUid?: number | null) =>
    call<SquadDto>("squad_read", { snapshotId, clubUid }),
  squadBestXi: (
    snapshotId: number,
    formation: string,
    clubUid?: number | null,
    firstTeamOnly = false
  ) =>
    call<SquadBestXiDto>("squad_best_xi", { snapshotId, formation, clubUid, firstTeamOnly }),
  squadBulkPresets: () => call<SquadBulkPresetDto[]>("squad_bulk_presets"),
  squadBulkApply: (
    savePath: string,
    presetId: string,
    playerUids: number[],
    firstTeamOnly = false
  ) =>
    call<{ applied: boolean; affectedCount: number }>("squad_bulk_apply", {
      savePath,
      presetId,
      playerUids,
      firstTeamOnly,
    }),

  fixturesRead: (snapshotId: number, clubUid?: number | null) =>
    call<FixturesDto>("fixtures_read", { snapshotId, clubUid }),
  compareSnapshots: (leftSnapshotId: number, rightSnapshotId: number, entityKind?: string) =>
    call<CompareSnapshotsDto>("compare_snapshots", {
      leftSnapshotId,
      rightSnapshotId,
      entityKind,
    }),
  tablesList: (snapshotId: number) =>
    call<CatalogTableSummaryDto[]>("tables_list", { snapshotId }),
  tableRead: (snapshotId: number, tableName: string, offset = 0, limit = 100, search?: string) =>
    call<TableReadResultDto>("table_read", { snapshotId, tableName, offset, limit, search }),
  newgensRead: (snapshotId: number, search?: string, limit = 200) =>
    call<NewGensDto>("newgens_read", { snapshotId, search, limit }),

  manageCatalog: () => call<ManageToolDto[]>("manage_catalog"),
  manageLiveProbe: () => call<ManageLiveProbeDto>("manage_live_probe"),
  manageActionRun: (tool: string, args: Record<string, unknown>, preview = true) =>
    call<ManageActionResultDto>("manage_action_run", { tool, args, preview }),
  manageDoctor: () => call<ManageDoctorDto>("manage_doctor"),
  manageSetupPlugin: (dryRun = false) =>
    call<{ installed: boolean; path: string; message: string }>("manage_setup_plugin", { dryRun }),

  chatAgentsStatus: () => call<ChatAgentStatusDto[]>("chat_agents_status"),
  chatSessionStart: (agent: ChatAgentId, careerKey?: string | null) =>
    call<ChatSessionDto>("chat_session_start", { agent, careerKey }),
  chatSend: (conversationId: string, text: string, context: ChatContextPayload) =>
    call<{ accepted: boolean }>("chat_send", { conversationId, text, context }),
  chatCancel: (conversationId: string) =>
    call<{ cancelled: boolean }>("chat_cancel", { conversationId }),
  chatSetOption: (conversationId: string, optionId: string, valueId: string) =>
    call<{ ok: boolean; configOptions?: ChatConfigOptionDto[] }>("chat_set_option", {
      conversationId,
      optionId,
      valueId,
    }),
  chatAnswerPermission: (conversationId: string, requestId: string, optionId: string) =>
    call<{ ok: boolean }>("chat_answer_permission", {
      conversationId,
      requestId,
      optionId,
    }),
  chatNewConversation: (agent: ChatAgentId, careerKey?: string | null) =>
    call<ChatSessionDto>("chat_new_conversation", { agent, careerKey }),
  chatHistoryList: (careerKey?: string | null) =>
    call<ChatConversationSummaryDto[]>("chat_history_list", { careerKey }),
  chatConversationOpen: (conversationId: string) =>
    call<ChatSessionDto>("chat_conversation_open", { conversationId }),
  chatConversationDelete: (conversationId: string) =>
    call<{ deleted: boolean }>("chat_conversation_delete", { conversationId }),
};

export async function onChatEvent(
  handler: (event: ChatStreamEvent) => void
): Promise<UnlistenFn> {
  if (isTauriRuntime()) {
    return subscribeTauriChatEvent(handler);
  }
  return subscribeMockEvent("chat:event", handler);
}

export async function onImportProgress(
  handler: (event: ImportProgressEvent) => void
): Promise<UnlistenFn> {
  if (isTauriRuntime()) {
    return subscribeTauriImportProgress(handler);
  }
  return subscribeMockEvent("import:progress", handler);
}
