import type {
  SavesChangedEvent,
  CustomFieldOpDto,
  PlayerEditFieldDto,
  WritableFieldSpecDto,
  FixtureMatchStatDto,
  CompetitionsOverviewDto,
  DiscoveredPackDto,
  NewGenScanDto,
  NewGenTeamCoverageDto,
  NewGenPlanDto,
  NewGenApplyOutcomeDto,
} from "./ipc";
/**
 * Type-safe wire adapter bridging every frontend `ipc.*` command and event
 * subscription in `ui/src/lib/ipc.ts` to the exact Rust Tauri v2 commands and
 * camelCase DTOs in `crates/fm-desktop/`.
 */

import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Language } from "@/lib/i18n";
import type { DateStyle, ThemeMode, TimeStyle, WagePeriod } from "@/lib/theme";
import type {
  AppBootstrapDto,
  BestXiSlotDto,
  CareerGroupDto,
  CatalogPruneResultDto,
  CatalogTableSummaryDto,
  ChatAgentId,
  ChatAgentStatusDto,
  ChatAuthMethodDto,
  ChatCommandDto,
  ChatConfigOptionDto,
  ChatConfigOptionValueDto,
  ChatContextPayload,
  ChatConversationSummaryDto,
  ChatEntryDto,
  ChatPermissionDto,
  ChatPermissionOptionDto,
  ChatSessionDto,
  ChatStreamEvent,
  ChatToolCallDto,
  ClubProfileDto,
  ClubRowDto,
  ClubsQueryParams,
  ClubsQueryResultDto,
  CompareChangeDto,
  CompareRowDiffDto,
  CompareSnapshotsDto,
  CompareTableSummaryDto,
  DashboardContractAlertDto,
  DashboardDto,
  DashboardInjuryDto,
  DashboardNextMatchDto,
  FixtureRowDto,
  FixturesDto,
  ImportProgressEvent,
  ManageActionResultDto,
  ManageDoctorCheckDto,
  ManageDoctorDto,
  ManageLiveBlockerDto,
  ManageLiveProbeDto,
  ManageToolDto,
  ManageToolParamDto,
  NewGenRowDto,
  NewGensDto,
  PlayerEditPatchDto,
  PlayerHistoryDto,
  PlayerProfileDto,
  PlayerProgressionDto,
  PlayerRowDto,
  PlayerSeasonHistoryRowDto,
  PlayersQueryParams,
  PlayersQueryResultDto,
  PreferencesDto,
  RoleSuitabilityDto,
  SaveBackupDto,
  SaveEditJournalDto,
  SaveItemDto,
  SavedFilterDto,
  SquadBestXiDto,
  SquadBulkPresetDto,
  SquadDto,
  SquadPlayerDto,
  StaffProfileDto,
  StaffQueryParams,
  StaffQueryResultDto,
  StaffRowDto,
  TableReadResultDto,
} from "@/lib/ipc";

// ---------------------------------------------------------------------------
// Rust Tauri v2 Wire DTOs (mirroring crates/fm-desktop/src/dto.rs)
// ---------------------------------------------------------------------------

interface RustChatPreferencesDto {
  agent: string;
  customCommand: string;
  open: boolean;
  width: number;
  proposals: boolean;
  claudeLogin: string;
  piLocal: boolean;
  choices: Record<string, Record<string, string>>;
}

interface RustPreferencesDto {
  dateStyle: string;
  timeStyle: string;
  zone: string;
  seconds: boolean;
  importTime: string;
  autoImport: boolean;
  currencyCode: string;
  moneyScale: number;
  wagePeriod: string;
  theme: string;
  uiScale: number;
  bridgeAddr: string;
  fogOfWar: boolean;
  language: string;
  autoPollLive: boolean;
  playerColumns: string[];
  chat: RustChatPreferencesDto;
}

interface RustGraphicsSummaryDto {
  summary: string;
  faces: number;
  clubLogos: number;
  competitionLogos: number;
  flags: number;
  roots: string[];
  configuredFolder: string | null;
}

interface RustSaveEntryDto {
  path: string;
  name: string;
  fileName: string;
  sizeBytes: number;
  modifiedMs: number | null;
  lastSavedLabel: string;
  game: string | null;
  build: string | null;
  knownBuild: boolean;
  gameDate: string | null;
  error: string | null;
  readMs: number;
  snapshotId: number | null;
  writtenSinceImport: boolean;
}

interface RustCareerGroupDto {
  name: string;
  saves: RustSaveEntryDto[];
}

interface RustSnapshotDto {
  id: number;
  source: string;
  saveName: string;
  game: string;
  build: string;
  gameDate: string | null;
  sizeBytes: number;
  importedAt: string;
}

interface RustBootstrapState {
  preferences: RustPreferencesDto;
  saves: RustSaveEntryDto[];
  careers: RustCareerGroupDto[];
  snapshots: RustSnapshotDto[];
  graphicsSummary: RustGraphicsSummaryDto;
  catalogPath: string;
  version: string;
}

interface RustChooseFolderResult {
  folder: string | null;
  saves: RustSaveEntryDto[];
}

interface RustImportProgressEvent {
  savePath: string;
  table: string;
  completed: number;
  total: number;
  done: boolean;
  error: string | null;
  snapshotId: number | null;
}

interface RustBackupDto {
  path: string;
  fileName: string;
  saveName: string;
  createdAt: string;
  sizeBytes: number;
  gameDate: string | null;
  label: string | null;
}

interface RustPruneResultDto {
  deletedCount: number;
  deletedIds: number[];
  bytesBefore: number;
  bytesAfter: number;
  ms: number;
}

interface RustFixtureDto {
  fixtureUid: number | null;
  opponentUid: number | null;
  opponentUniqueId?: number | null;
  competitionId: number | null;
  date: string;
  competition: string;
  opponent: string;
  venue: string;
  played: boolean;
  score: string | null;
  resultTag: string | null;
  goalsFor: number | null;
  goalsAgainst: number | null;
}

interface RustDashboardFinancesDto {
  month: string | null;
  balance: number | null;
  income: number | null;
  expenditure: number | null;
  transferBudget?: number | null;
  wageBudget?: number | null;
  balanceFormatted: string | null;
  incomeFormatted: string | null;
  expenditureFormatted: string | null;
}

interface RustContractAlertDto {
  playerUid: number;
  uniqueId?: number | null;
  name: string;
  position?: string;
  age?: number | null;
  contractEnd: string;
  wage?: number | null;
}

interface RustInjuredPlayerDto {
  playerUid?: number;
  uniqueId?: number | null;
  name: string;
  position?: string;
  detail: string;
  returnEstimate?: string;
}

interface RustSquadHealthDto {
  firstTeam: number;
  total: number;
  avgAge: number | null;
  avgCa: number | null;
  expiring6m: number;
  injuredCount: number;
  suspended: number;
  loanedIn: number;
  loanedOut: number;
  injuredPlayers: RustInjuredPlayerDto[];
}

interface RustDashboardSignalDto {
  severity: string;
  title: string;
  detail: string;
}

interface RustDashboardDto {
  clubName: string | null;
  clubUid: number | null;
  clubUniqueId?: number | null;
  managerName?: string | null;
  inGameDate: string | null;
  nextMatch: RustFixtureDto | null;
  recentResults: RustFixtureDto[];
  finances: RustDashboardFinancesDto;
  wageSpend?: number | null;
  expiringContracts?: RustContractAlertDto[];
  shortlistCount?: number;
  leaguePosition?: number | null;
  leagueName?: string | null;
  points?: number | null;
  played?: number | null;
  goalDifference?: number | null;
  squadHealth: RustSquadHealthDto;
  signals: RustDashboardSignalDto[];
}

interface RustFixturesDto {
  clubName: string | null;
  clubUid: number | null;
  clubUniqueId?: number | null;
  inGameDate: string | null;
  upcoming: RustFixtureDto[];
  played: RustFixtureDto[];
}

interface RustPlayersQueryReq {
  saveId: number;
  search: string;
  club: string;
  position: string;
  nationality: string;
  minCa: number | null;
  maxCa: number | null;
  minPa: number | null;
  maxPa: number | null;
  minAge: number | null;
  maxAge: number | null;
  maxWage: number | null;
  maxValue: number | null;
  expiringMonths: number | null;
  freeAgentsOnly: boolean;
  wonderkidsOnly: boolean;
  myClubOnly: boolean;
  shortlistOnly: boolean;
  sameGenderOnly: boolean;
  minRoleScore: number | null;
  roleCode: string | null;
  sortBy: string | null;
  sortDir: string | null;
  offset: number;
  limit: number;
}

interface RustPlayerSummaryDto {
  ordinal: number;
  uid: number;
  uniqueId: number | null;
  name: string;
  clubUid: number | null;
  club: string | null;
  clubGender: number | null;
  nationId: number | null;
  nation: string | null;
  age: number | null;
  currentAbility: number;
  potentialAbility: number | null;
  wage: number | null;
  contractEnd: string | null;
  transferValue: number | null;
  estimatedValueMin: number | null;
  estimatedValueMax: number | null;
  position: string;
  positions: string[];
  shortlisted: boolean;
  hasNote: boolean;
  roleScore: number | null;
}

interface RustPlayersQueryRes {
  total: number;
  filtered: number;
  rows: RustPlayerSummaryDto[];
  managedClubUid: number | null;
}

interface RustAttributeItemDto {
  key: string;
  label: string;
  value: number | null;
}

interface RustAttributeGroupDto {
  label: string;
  items: RustAttributeItemDto[];
}

interface RustRoleRatingDto {
  roleCode: string;
  roleName: string;
  bestPosition: string;
  score: number;
  attributeScore: number;
  positionFamiliarity: number;
}

interface RustRadarScoresDto {
  attacking: number;
  technical: number;
  mental: number;
  physical: number;
  defending: number;
  speed: number;
}

interface RustKeyValueDto {
  label: string;
  value: string;
  note: string | null;
}

interface RustPositionFamiliarityDto {
  position: string;
  rating: number;
}

interface RustPlayerProfileDto {
  saveId: number;
  ordinal: number;
  uid: number;
  uniqueId: number | null;
  name: string;
  clubUid: number | null;
  club: string | null;
  nation: string | null;
  age: number | null;
  currentAbility: number | null;
  potentialAbility: number | null;
  potentialRange: string | null;
  positions: string[];
  positionFamiliarity: RustPositionFamiliarityDto[];
  attributeGroups: RustAttributeGroupDto[];
  roleRatings: RustRoleRatingDto[];
  radarScores: RustRadarScoresDto;
  info: RustKeyValueDto[];
  contract: RustKeyValueDto[];
  traits: string[];
  unmappedTraits: number;
  hidden: RustAttributeItemDto[];
  note: string;
  shortlisted: boolean;
  condition: number | null;
  sharpness: number | null;
  reputation: RustKeyValueDto[];
  rawJson: string;
}

interface RustSeasonHistoryDto {
  season: number | null;
  club: string | null;
  kind: string;
  appearances: number | null;
  goals: number | null;
  assists: number | null;
  rating: number | null;
}

interface RustProgressionPointDto {
  saveId: number;
  gameDate: string | null;
  importedAt: string;
  age: number | null;
  club: string | null;
  currentAbility: number | null;
  potentialAbility: number | null;
  transferValue: number | null;
  wage: number | null;
  attributes: Record<string, number>;
}

interface RustEditOutcomeDto {
  outputPath: string;
  journalPath: string | null;
  edits: number;
  players: number;
  ms: number;
}

interface RustSavedFilterDto {
  name: string;
  search: string;
  club: string;
  position: string;
  minCa: string;
  maxCa: string;
  minPa: string;
  maxPa: string;
  minAge: string;
  maxAge: string;
  maxWage: string;
  contractBefore: string;
  maxValue: string;
  minFamiliarity: string;
  myClubOnly: boolean;
  shortlistOnly: boolean;
}

interface RustCatalogRowDto {
  ordinal: number;
  uid: number;
  uniqueId: number | null;
  clubUid: number | null;
  cells: (string | null)[];
  extra?: Record<string, unknown> | null;
}

interface RustCatalogQueryRes {
  total: number;
  filtered: number;
  headers: string[];
  rows: RustCatalogRowDto[];
}

interface RustProfileGroupDto {
  title: string;
  fields: RustKeyValueDto[];
}

interface RustClubSummaryDto {
  name: string;
  shortName: string | null;
  nation: string | null;
  reputation: number | null;
  gender: string | null;
  latestBalance: string | null;
  transferBudget: string | null;
  wageBudget: string | null;
  stadiumName: string | null;
  stadiumCapacity: string | null;
  staffCount: number;
}

interface RustClubStaffItemDto {
  uid: number | null;
  uniqueId: number | null;
  name: string;
  job: string;
  age: number | null;
  ca: number | null;
  pa: number | null;
  wage: string | null;
  contractEnd: string | null;
}

interface RustClubProfileDto {
  saveId: number;
  uid: number;
  uniqueId: number | null;
  name: string;
  summary: RustClubSummaryDto;
  staffRoster: RustClubStaffItemDto[];
  groups: RustProfileGroupDto[];
  note: string;
  rawJson: string;
}

interface RustStaffProfileDto {
  saveId: number;
  ordinal: number;
  uid: number;
  uniqueId: number | null;
  name: string;
  job: string | null;
  clubName: string | null;
  clubUid: number | null;
  nation: string | null;
  wage: string | null;
  contractEnd: string | null;
  ca: number | null;
  pa: number | null;
  age: number | null;
  groups: RustProfileGroupDto[];
  rawJson: string;
}

interface RustSquadPlayerDto {
  uid: number;
  uniqueId: number | null;
  name: string;
  age: number | null;
  position: string;
  positions: string[];
  ca: number;
  pa: number | null;
  value: number | null;
  wage: number | null;
  contractEnd: string | null;
  teamSlot: number | null;
  onLoan: boolean;
  suspended: boolean;
  injured: boolean;
  condition: number | null;
  sharpness: number | null;
}

interface RustSquadDto {
  clubName: string;
  clubUid: number;
  clubUniqueId?: number | null;
  formation?: string | null;
  inGameDate: string | null;
  rows: RustSquadPlayerDto[];
}

interface RustBestXiStarterDto {
  slotLabel: string;
  roleCode: string;
  roleName: string;
  pitchRow: number;
  pitchCol: number;
  playerUid: number;
  uniqueId: number | null;
  playerName: string;
  score: number;
  age: number | null;
  ca: number | null;
  injured: boolean;
  naturalPosition: string;
  positionFamiliarity: number;
}

interface RustBestXiBenchDto {
  playerUid: number;
  uniqueId: number | null;
  playerName: string;
  age: number | null;
  ca: number | null;
  naturalPosition: string;
  bestRoleCode: string;
  bestRoleName: string;
  bestScore: number;
  injured: boolean;
}

interface RustBestXiDto {
  formation: string;
  averageRating: number;
  consideredPlayers: number;
  starters: RustBestXiStarterDto[];
  bench: RustBestXiBenchDto[];
  availableFormations: string[];
}

interface RustCustomFieldOpDto {
  field: string;
  op: string;
  value: number;
}

interface RustBulkPresetDto {
  name: string;
  builtin: boolean;
  fields: RustCustomFieldOpDto[];
}

interface RustTableDiffDto {
  table: string;
  label: string;
  key: string[];
  oldImported: boolean;
  newImported: boolean;
  comparable: boolean;
  oldRows: number;
  newRows: number;
  unchanged: number;
  added: number;
  removed: number;
  keysAdded: number;
  keysRemoved: number;
  keysChanged: number;
}

interface RustSnapshotDiffDto {
  old: RustSnapshotDto;
  new: RustSnapshotDto;
  tables: RustTableDiffDto[];
}

interface RustTableMetaDto {
  name: string;
  label: string;
  carriesSeason: boolean;
  rowCount?: number;
  compressedBytes?: number;
  columns?: string[];
}

interface RustRowDiffDto {
  key: string[];
  name: string | null;
  change: "added" | "removed" | "changed";
  fields: { path: string; old: string; new: string }[];
}

interface RustEditJournalDto {
  path: string;
  fileName: string;
  saveName: string;
  modifiedMs: number;
  edits: number;
  sizeBytes: number;
}

interface RustUndoOutcomeDto {
  outputPath: string;
  restoredFields: number;
}

interface RustTablePageDto {
  table: string;
  total: number;
  offset: number;
  limit: number;
  columns: string[];
  rows: Record<string, unknown>[];
  summary: string;
}

interface RustManageParamSpecDto {
  name: string;
  description: string;
  required: boolean;
  kind: string;
  enumValues: string[];
  minimum: number | null;
  maximum: number | null;
  defaultValue: unknown;
}

interface RustManageActionSpecDto {
  name: string;
  title: string;
  description: string;
  domain: string;
  domainLabel: string;
  backend?: string;
  readOnly: boolean;
  destructive?: boolean;
  hasExpectGuard?: boolean;
  requiresApply: boolean;
  params: RustManageParamSpecDto[];
  inputSchema: unknown;
}

interface RustLiveStatusDto {
  connected: boolean;
  addr: string;
  error: string | null;
  flowState: string | null;
  isLiveMatch: boolean;
  matchScreen: string | null;
  inGameDate: string | null;
  clubName: string | null;
  incomingOffer: string | null;
  blockers: string[];
}

interface RustActionErrorDto {
  code: string;
  message: string;
  nextStep: string;
  retryable: boolean;
}

interface RustActionRunDto {
  action: string;
  title: string;
  applied: boolean;
  ms: number;
  ok: boolean;
  data: unknown;
  error: RustActionErrorDto | null;
}

interface RustDoctorCheckDto {
  name: string;
  status: string;
  detail: string;
  nextStep: string | null;
}

interface RustSetupStepDto {
  what: string;
  done: boolean;
}

interface RustAgentInfoDto {
  id: string;
  label: string;
  installed: boolean;
  loginHint: string;
  fenced: boolean;
}

interface RustChatOptionChoiceDto {
  id: string;
  label: string;
  group: string | null;
}

interface RustChatConfigOptionDto {
  id: string;
  label: string;
  category: string;
  currentValue: string;
  options: RustChatOptionChoiceDto[];
}

interface RustChatUsageDto {
  used: number;
  size: number;
}

interface RustChatStateDto {
  status: string;
  agentId: string;
  conversationId: number | null;
  career: string | null;
  title: string | null;
  resumed?: boolean;
  entries: unknown[];
  configOptions: RustChatConfigOptionDto[];
  usage: RustChatUsageDto | null;
  loginHint: string | null;
  authMethods?: ChatAuthMethodDto[];
  availableCommands?: ChatCommandDto[];
  error: string | null;
}

interface RustConversationSummaryDto {
  id: number;
  career: string;
  agent: string;
  title: string;
  updatedAt: string;
  createdAt: string;
  messageCount?: number;
}

interface RustChatEventEnvelope {
  kind: string;
  payload: Record<string, unknown>;
}

// ---------------------------------------------------------------------------
// Client-side Lookup Caches (snapshotId <-> savePath / career / ordinals)
// ---------------------------------------------------------------------------

const savePathBySnapshotId = new Map<number, string>();
const careerBySnapshotId = new Map<number, string>();
const careerBySavePath = new Map<string, string>();
const importedAtBySnapshotId = new Map<number, number>();
const ordinalByPlayerKey = new Map<string, number>();
const ordinalByStaffKey = new Map<string, number>();
const managedClubUidBySnapshotId = new Map<number, number | null>();
const clubUniqueIdByUid = new Map<number, number>();
let lastClubCacheSnapshotId: number | null = null;
function syncClubCacheSnapshot(snapshotId: number | null | undefined): void {
  if (snapshotId == null) return;
  if (lastClubCacheSnapshotId !== null && lastClubCacheSnapshotId !== snapshotId) {
    clubUniqueIdByUid.clear();
  }
  lastClubCacheSnapshotId = snapshotId;
}

let defaultSavePath: string | null = null;
let cachedGraphicsFolders: string[] = [];
let cachedPreferences: PreferencesDto | null = null;
let activeChatCareer: string | null = null;
let activeChatAgent: ChatAgentId = "opencode";
let activeChatConversationId: string | null = null;

// ---------------------------------------------------------------------------
// Primitive & Parsing Helpers
// ---------------------------------------------------------------------------

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function asString(v: unknown): string | null {
  return typeof v === "string" && v.trim().length > 0 ? v.trim() : null;
}

function asNumber(v: unknown): number | null {
  if (typeof v === "number" && Number.isFinite(v)) return v;
  if (typeof v === "string" && v.trim().length > 0) {
    const n = Number(v.trim());
    return Number.isFinite(n) ? n : null;
  }
  return null;
}

function toIntOpt(v: string | null | undefined): number | null {
  if (!v) return null;
  const cleaned = v.replace(/,/g, "").trim();
  if (!cleaned) return null;
  const n = Number.parseInt(cleaned, 10);
  return Number.isFinite(n) ? n : null;
}

function parseTimestampMs(raw: string | null | undefined): number {
  if (!raw) return Date.now();
  const trimmed = raw.trim();
  // RFC3339 / ISO with explicit offset or Z: parse directly.
  if (/[zZ]$|[+-]\d{2}:?\d{2}$/.test(trimmed)) {
    const direct = Date.parse(trimmed);
    if (!Number.isNaN(direct)) return direct;
  }
  // Local wall-clock timestamp ("YYYY-MM-DD HH:MM" or "YYYY-MM-DDTHH:MM"): parse as local time (do not force Z).
  const localNorm = trimmed.includes("T") ? trimmed : trimmed.replace(" ", "T");
  const parsed = Date.parse(localNorm);
  if (!Number.isNaN(parsed)) return parsed;
  const fallback = Date.parse(trimmed);
  return Number.isNaN(fallback) ? Date.now() : fallback;
}

function safeParseJsonObject(raw: string | null | undefined): Record<string, unknown> {
  if (!raw) return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    return isRecord(parsed) ? parsed : {};
  } catch {
    return {};
  }
}

function daysBetweenIso(fromIso: string | null | undefined, toIso: string | null | undefined): number {
  if (!fromIso || !toIso) return 0;
  const a = Date.parse(`${fromIso.slice(0, 10)}T00:00:00Z`);
  const b = Date.parse(`${toIso.slice(0, 10)}T00:00:00Z`);
  if (Number.isNaN(a) || Number.isNaN(b)) return 0;
  return Math.max(0, Math.round((b - a) / 86_400_000));
}

function normalizeVenue(venue: string | null | undefined): "home" | "away" | "neutral" {
  const v = (venue ?? "").trim().toLowerCase();
  if (v === "h" || v === "home") return "home";
  if (v === "a" || v === "away") return "away";
  return "neutral";
}

function normalizeMatchResult(
  tag: string | null | undefined,
  goalsFor: number | null | undefined,
  goalsAgainst: number | null | undefined,
  played: boolean
): "W" | "D" | "L" | null {
  const t = (tag ?? "").trim().toUpperCase();
  if (t === "W" || t === "D" || t === "L") return t;
  if (played && goalsFor != null && goalsAgainst != null) {
    if (goalsFor > goalsAgainst) return "W";
    if (goalsFor < goalsAgainst) return "L";
    return "D";
  }
  return null;
}

function toSnakeCase(input: string): string {
  return input
    .trim()
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/[\s\-]+/g, "_")
    .toLowerCase();
}

function packIsoDateYyyymmdd(raw: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(raw.trim());
  if (!m) {
    const digits = raw.replace(/\D/g, "");
    if (digits.length === 8) {
      const n = Number.parseInt(digits, 10);
      return Number.isFinite(n) ? n : null;
    }
    return null;
  }
  return Number.parseInt(`${m[1]}${m[2]}${m[3]}`, 10);
}

// ---------------------------------------------------------------------------
// Preferences Mapping (Rust <-> TypeScript)
// ---------------------------------------------------------------------------

function mapRustLanguage(raw: string | null | undefined): Language {
  const v = (raw ?? "").trim().toLowerCase();
  return v === "pt" || v === "portuguese" ? "pt" : "en";
}

function mapTsLanguageToRust(lang: Language | string | undefined): string {
  return lang === "pt" || lang === "portuguese" ? "portuguese" : "english";
}

function extractGraphicsFolders(summary?: RustGraphicsSummaryDto | null): string[] {
  if (!summary) return cachedGraphicsFolders;
  const set = new Set<string>();
  if (summary.configuredFolder && summary.configuredFolder.trim()) {
    set.add(summary.configuredFolder.trim());
  }
  for (const r of summary.roots ?? []) {
    if (r && r.trim()) set.add(r.trim());
  }
  const list = Array.from(set);
  cachedGraphicsFolders = list;
  return list;
}

function mapRustPrefsToTs(
  r: RustPreferencesDto,
  graphicsSummary?: RustGraphicsSummaryDto | null
): PreferencesDto {
  const folders = graphicsSummary ? extractGraphicsFolders(graphicsSummary) : cachedGraphicsFolders;
  const prefs: PreferencesDto = {
    dateStyle: (r.dateStyle || "european") as DateStyle,
    timeStyle: (r.timeStyle || "twenty_four") as TimeStyle,
    zone: r.zone === "utc" ? "utc" : "local",
    seconds: Boolean(r.seconds),
    importTime: r.importTime === "exact" ? "exact" : "relative",
    autoImport: Boolean(r.autoImport),
    currencyCode: r.currencyCode || "€",
    moneyScale: Number.isFinite(r.moneyScale) && r.moneyScale > 0 ? r.moneyScale : 1.0,
    wagePeriod: (r.wagePeriod || "weekly") as WagePeriod,
    theme: (r.theme === "light" || r.theme === "system" ? r.theme : "dark") as ThemeMode,
    uiScale: Number.isFinite(r.uiScale) && r.uiScale > 0 ? r.uiScale : 1.0,
    bridgeAddr: r.bridgeAddr ?? "",
    fogOfWar: Boolean(r.fogOfWar),
    language: mapRustLanguage(r.language),
    autoPollLive: Boolean(r.autoPollLive),
    playerColumns:
      Array.isArray(r.playerColumns) && r.playerColumns.length > 0
        ? r.playerColumns
        : ["nationality", "value", "wage"],
    graphicsFolders: folders,
    chat: {
      agent: r.chat?.agent || "opencode",
      customCommand: r.chat?.customCommand ?? "",
      open: Boolean(r.chat?.open ?? true),
      width: Number.isFinite(r.chat?.width) && r.chat.width > 0 ? r.chat.width : 420,
      proposals: Boolean(r.chat?.proposals ?? true),
      claudeLogin: r.chat?.claudeLogin === "api_key" ? "api_key" : "subscription",
      piLocal: Boolean(r.chat?.piLocal),
      choices: r.chat?.choices ?? {},
    },
  };
  cachedPreferences = prefs;
  return prefs;
}

function mapTsPrefsToRust(p: PreferencesDto): RustPreferencesDto {
  if (Array.isArray(p.graphicsFolders)) {
    cachedGraphicsFolders = p.graphicsFolders.slice();
  }
  return {
    dateStyle: p.dateStyle,
    timeStyle: p.timeStyle,
    zone: p.zone,
    seconds: Boolean(p.seconds),
    importTime: p.importTime,
    autoImport: Boolean(p.autoImport),
    currencyCode: p.currencyCode,
    moneyScale: p.moneyScale,
    wagePeriod: p.wagePeriod,
    theme: p.theme,
    uiScale: p.uiScale,
    bridgeAddr: p.bridgeAddr,
    fogOfWar: Boolean(p.fogOfWar),
    language: mapTsLanguageToRust(p.language),
    autoPollLive: Boolean(p.autoPollLive),
    playerColumns: p.playerColumns,
    chat: {
      agent: p.chat.agent,
      customCommand: p.chat.customCommand,
      open: Boolean(p.chat.open),
      width: p.chat.width,
      proposals: Boolean(p.chat.proposals),
      claudeLogin: p.chat.claudeLogin,
      piLocal: Boolean(p.chat.piLocal),
      choices: p.chat.choices ?? {},
    },
  };
}

// ---------------------------------------------------------------------------
// Saves & Career Group Caching / Mapping
// ---------------------------------------------------------------------------

function normalizeCareerKey(name: string): string {
  return name
    .replace(/\s*\(v\d+\)\s*$/i, "")
    .replace(/\s*-\s*backup.*$/i, "")
    .replace(/\s+\d{4}-\d{2}-\d{2}.*$/, "")
    .trim() || name;
}

function registerSnapshotsInCache(snapshots: RustSnapshotDto[]): void {
  for (const snap of snapshots) {
    if (snap.source) {
      savePathBySnapshotId.set(snap.id, snap.source);
      if (snap.saveName) {
        careerBySavePath.set(snap.source, snap.saveName);
      }
    }
    if (snap.saveName) {
      careerBySnapshotId.set(snap.id, snap.saveName);
    }
    if (snap.importedAt) {
      importedAtBySnapshotId.set(snap.id, parseTimestampMs(snap.importedAt));
    }
  }
}

function mapSaveEntry(
  entry: RustSaveEntryDto,
  careerName: string,
  isLastPlayed: boolean
): SaveItemDto {
  const careerKey = careerName || normalizeCareerKey(entry.name);
  if (entry.snapshotId != null) {
    savePathBySnapshotId.set(entry.snapshotId, entry.path);
    careerBySnapshotId.set(entry.snapshotId, entry.name || careerKey);
  }
  careerBySavePath.set(entry.path, entry.name || careerKey);
  if (!defaultSavePath) {
    defaultSavePath = entry.path;
  }

  const gameVersion = [entry.game, entry.build].filter(Boolean).join(" ") || "FM";
  const importedAt =
    entry.snapshotId != null ? (importedAtBySnapshotId.get(entry.snapshotId) ?? null) : null;

  return {
    id: entry.path,
    path: entry.path,
    fileName: entry.fileName,
    careerKey,
    careerName: careerKey,
    managerName: "",
    clubName: entry.name,
    clubUid: null,
    clubUniqueId: null,
    gameDate: entry.gameDate ?? "",
    modifiedAt: entry.modifiedMs ?? 0,
    sizeBytes: entry.sizeBytes,
    snapshotId: entry.snapshotId ?? null,
    importedAt,
    isStale: Boolean(entry.writtenSinceImport),
    isLastPlayed,
    gameVersion,
    knownBuild: entry.knownBuild,
  };
}

function mapSavesAndCareers(
  rustSaves: RustSaveEntryDto[],
  rustCareers?: RustCareerGroupDto[]
): { saves: SaveItemDto[]; careers: CareerGroupDto[] } {
  const careerByPath = new Map<string, string>();
  if (rustCareers) {
    for (const grp of rustCareers) {
      for (const s of grp.saves) {
        careerByPath.set(s.path, grp.name);
      }
    }
  }

  if (rustSaves.length > 0) {
    defaultSavePath = rustSaves[0].path;
  }

  const saves: SaveItemDto[] = rustSaves.map((entry, idx) => {
    const career = careerByPath.get(entry.path) ?? normalizeCareerKey(entry.name);
    return mapSaveEntry(entry, career, idx === 0);
  });

  if (rustCareers && rustCareers.length > 0) {
    const saveByPath = new Map(saves.map((s) => [s.path, s]));
    const careers: CareerGroupDto[] = rustCareers.map((grp, idx) => {
      const grpSaves = grp.saves
        .map((s) => saveByPath.get(s.path) ?? mapSaveEntry(s, grp.name, false))
        .sort((a, b) => b.modifiedAt - a.modifiedAt);
      const latest = grpSaves[0];
      return {
        careerKey: grp.name,
        careerName: grp.name,
        clubName: latest?.clubName ?? grp.name,
        clubUniqueId: latest?.clubUniqueId ?? null,
        latestGameDate: latest?.gameDate ?? "",
        isLastPlayed: idx === 0,
        saves: grpSaves,
      };
    });
    return { saves, careers };
  }

  // Group client-side when scanning saves without explicit CareerGroupDto[]
  const grouped = new Map<string, SaveItemDto[]>();
  for (const s of saves) {
    const list = grouped.get(s.careerKey);
    if (list) list.push(s);
    else grouped.set(s.careerKey, [s]);
  }
  const careers: CareerGroupDto[] = Array.from(grouped.entries()).map(([key, list], idx) => {
    const sorted = list.slice().sort((a, b) => b.modifiedAt - a.modifiedAt);
    const latest = sorted[0];
    return {
      careerKey: key,
      careerName: key,
      clubName: latest?.clubName ?? key,
      clubUniqueId: latest?.clubUniqueId ?? null,
      latestGameDate: latest?.gameDate ?? "",
      isLastPlayed: idx === 0,
      saves: sorted,
    };
  });

  return { saves, careers };
}

async function resolveSavePath(
  snapshotId?: number | null,
  explicitSavePath?: string | null
): Promise<string> {
  if (explicitSavePath && explicitSavePath.trim().length > 0) {
    if (snapshotId != null) {
      savePathBySnapshotId.set(snapshotId, explicitSavePath.trim());
    }
    return explicitSavePath.trim();
  }
  if (snapshotId != null) {
    const cached = savePathBySnapshotId.get(snapshotId);
    if (cached) return cached;
  }
  // Lazily warm cache from backend bootstrap so direct view calls never fail.
  try {
    const boot = await tauriInvoke<RustBootstrapState>("app_bootstrap");
    registerSnapshotsInCache(boot.snapshots);
    mapSavesAndCareers(boot.saves, boot.careers);
    if (snapshotId != null) {
      const warmed = savePathBySnapshotId.get(snapshotId);
      if (warmed) return warmed;
    }
    if (boot.saves.length > 0) {
      return boot.saves[0].path;
    }
  } catch {
    // Fall through to cached default
  }
  if (defaultSavePath) return defaultSavePath;
  throw new Error(
    snapshotId != null
      ? `No save file path found for snapshot ${snapshotId}.`
      : "No active Football Manager save file selected."
  );
}

// ---------------------------------------------------------------------------
// Live Probe & Manage Mapping
// ---------------------------------------------------------------------------

function mapRustLiveStatus(r: RustLiveStatusDto): ManageLiveProbeDto {
  const blockers: ManageLiveBlockerDto[] = (r.blockers ?? []).map((title, idx) => ({
    id: `blocker-${idx}`,
    kind: "blocker",
    title,
    detail: title,
  }));
  return {
    connected: Boolean(r.connected),
    bridgeAddr: r.addr ?? "",
    gameVersion: null,
    inGameDate: r.inGameDate ?? null,
    clubName: r.clubName ?? null,
    inLiveMatch: Boolean(r.isLiveMatch),
    screenName: r.matchScreen ?? r.flowState ?? null,
    blockers,
    probedAt: Date.now(),
  };
}

function offlineLiveStatus(addr = ""): ManageLiveProbeDto {
  return {
    connected: false,
    bridgeAddr: addr,
    gameVersion: null,
    inGameDate: null,
    clubName: null,
    inLiveMatch: false,
    screenName: null,
    blockers: [],
    probedAt: Date.now(),
  };
}

function mapManageParamType(kind: string): ManageToolParamDto["type"] {
  switch (kind.trim().toLowerCase()) {
    case "integer":
    case "number":
      return "number";
    case "boolean":
      return "boolean";
    case "enum":
      return "enum";
    case "json":
      return "json";
    default:
      return "string";
  }
}

// ---------------------------------------------------------------------------
// Players, Profiles, Squad & Best XI Mapping
// ---------------------------------------------------------------------------

function mapPlayersQueryParamsToRust(params: PlayersQueryParams): RustPlayersQueryReq {
  const sortMap: Record<string, string> = {
    ca: "ca",
    pa: "pa",
    age: "age",
    name: "name",
    clubName: "club",
    club: "club",
    position: "position",
    nationality: "nation",
    nation: "nation",
    value: "value",
    estValue: "value",
    wage: "wage",
    contractEnd: "contractEnd",
    bestRoleScore: "roleScore",
    roleScore: "roleScore",
  };
  return {
    saveId: params.snapshotId,
    search: params.search ?? "",
    club: params.club ?? "",
    position: params.position ?? "",
    nationality: params.nationality ?? "",
    minCa: params.minCa ?? null,
    maxCa: params.maxCa ?? null,
    minPa: params.minPa ?? null,
    maxPa: params.maxPa ?? null,
    minAge: params.minAge ?? null,
    maxAge: params.maxAge ?? null,
    maxWage: params.maxWage ?? null,
    maxValue: params.maxValue ?? null,
    expiringMonths: params.expiringMonths ?? null,
    freeAgentsOnly: Boolean(params.freeAgentsOnly),
    wonderkidsOnly: Boolean(params.wonderkidsOnly),
    myClubOnly: Boolean(params.myClubOnly),
    shortlistOnly: Boolean(params.shortlistedOnly),
    sameGenderOnly: Boolean(params.sameGenderOnly),
    minRoleScore: params.minRoleScore ?? null,
    roleCode: params.roleCode ?? null,
    sortBy: params.sortBy ? (sortMap[params.sortBy] ?? params.sortBy) : "ca",
    sortDir: params.sortDir ?? "desc",
    offset: params.offset ?? 0,
    limit: params.limit ?? 100,
  };
}

function mapRustPlayerSummary(
  r: RustPlayerSummaryDto,
  snapshotId: number,
  managedClubUid: number | null,
  activeRoleCode?: string | null
): PlayerRowDto {
  ordinalByPlayerKey.set(`${snapshotId}:${r.uid}`, r.ordinal);
  const estValue =
    r.estimatedValueMin != null && r.estimatedValueMax != null
      ? Math.round((r.estimatedValueMin + r.estimatedValueMax) / 2)
      : (r.estimatedValueMin ?? r.estimatedValueMax ?? null);
  const clubUniqueId =
    r.clubUid != null ? (clubUniqueIdByUid.get(r.clubUid) ?? null) : null;

  return {
    uid: r.uid,
    ordinal: r.ordinal,
    uniqueId: r.uniqueId ?? null,
    name: r.name,
    clubUid: r.clubUid ?? null,
    clubUniqueId,
    clubName: r.club ?? "Free Agent",
    position: r.position,
    nationality: r.nation ?? "",
    age: r.age ?? 0,
    ca: r.currentAbility,
    pa: r.potentialAbility ?? null,
    value: r.transferValue ?? null,
    estValue,
    wage: r.wage ?? null,
    contractEnd: r.contractEnd ?? null,
    bestRole: r.roleScore != null ? (activeRoleCode ?? null) : null,
    bestRoleScore: r.roleScore ?? null,
    isMyClub: managedClubUid != null && r.clubUid === managedClubUid,
    isShortlisted: Boolean(r.shortlisted),
  };
}

function findKv(list: RustKeyValueDto[], label: string): string | null {
  const lower = label.toLowerCase();
  const hit = list.find((kv) => kv.label.toLowerCase() === lower);
  return hit ? hit.value : null;
}

function parseFirstInt(raw: string | null | undefined): number | null {
  if (!raw) return null;
  const m = /-?\d+/.exec(raw.replace(/,/g, ""));
  if (!m) return null;
  const n = Number.parseInt(m[0], 10);
  return Number.isFinite(n) ? n : null;
}

function mapRustPlayerProfile(r: RustPlayerProfileDto): PlayerProfileDto {
  const raw = safeParseJsonObject(r.rawJson);
  const contractObj = isRecord(raw.contract) ? raw.contract : null;
  const reputationObj = isRecord(raw.reputation) ? raw.reputation : null;

  const technical: Record<string, number> = {};
  const mental: Record<string, number> = {};
  const physical: Record<string, number> = {};
  const goalkeeping: Record<string, number> = {};
  const setPieces: Record<string, number> = {};
  const hidden: Record<string, number> = {};

  for (const grp of r.attributeGroups ?? []) {
    const lbl = grp.label.trim().toLowerCase();
    const target =
      lbl === "technical"
        ? technical
        : lbl === "mental"
          ? mental
          : lbl === "physical"
            ? physical
            : lbl === "goalkeeping"
              ? goalkeeping
              : lbl === "set pieces" || lbl === "set_pieces"
                ? setPieces
                : technical;
    for (const item of grp.items ?? []) {
      if (item.value != null) {
        target[item.label || item.key] = item.value;
      }
    }
  }

  for (const item of r.hidden ?? []) {
    if (item.value != null) {
      hidden[item.label || item.key] = item.value;
    }
  }

  const leftFoot =
    asNumber(raw.left_foot) ?? parseFirstInt(findKv(r.info, "Left Foot")) ?? 10;
  const rightFoot =
    asNumber(raw.right_foot) ?? parseFirstInt(findKv(r.info, "Right Foot")) ?? 10;
  const preferredFoot =
    leftFoot >= 15 && rightFoot >= 15
      ? "Either"
      : leftFoot > rightFoot
        ? "Left"
        : "Right";

  let releaseClause: number | null = null;
  if (contractObj && Array.isArray(contractObj.clauses)) {
    for (const cl of contractObj.clauses) {
      if (isRecord(cl)) {
        const kind = String(cl.kind ?? "").toLowerCase();
        if (kind.includes("release") || kind.includes("minimum_fee")) {
          const v = asNumber(cl.value);
          if (v != null && v > 0) {
            releaseClause = v;
            break;
          }
        }
      }
    }
  }

  const reputation =
    asNumber(reputationObj?.current) ??
    asNumber(reputationObj?.world) ??
    asNumber(reputationObj?.home) ??
    parseFirstInt(r.reputation?.[0]?.value) ??
    null;

  const positions =
    r.positions.length > 0
      ? r.positions
      : r.positionFamiliarity
          .filter((pf) => pf.rating >= 15)
          .sort((a, b) => b.rating - a.rating)
          .map((pf) => pf.position);

  const roles: RoleSuitabilityDto[] = (r.roleRatings ?? []).map((rr) => ({
    role: rr.roleName,
    duty: rr.roleCode,
    score: rr.score,
    position: rr.bestPosition,
  }));

  const managedUid = managedClubUidBySnapshotId.get(r.saveId) ?? null;
  const clubUniqueId =
    r.clubUid != null ? (clubUniqueIdByUid.get(r.clubUid) ?? null) : null;

  return {
    uid: r.uid,
    uniqueId: r.uniqueId ?? null,
    name: r.name,
    fullName: asString(raw.full_name) ?? asString(raw.legal_name) ?? r.name,
    clubUid: r.clubUid ?? null,
    clubUniqueId,
    clubName: r.club ?? "Free Agent",
    nationality: r.nation ?? "",
    secondNationality:
      asString(raw.second_nationality) ?? asString(raw.second_nation_id) ?? null,
    age: r.age ?? 0,
    birthDate: asString(raw.birth_date) ?? findKv(r.info, "Birth Date"),
    heightCm: asNumber(raw.height_cm) ?? parseFirstInt(findKv(r.info, "Height")),
    weightKg: asNumber(raw.weight_kg) ?? parseFirstInt(findKv(r.info, "Weight")),
    positions,
    preferredFoot,
    leftFoot,
    rightFoot,
    ca: r.currentAbility ?? null,
    pa: r.potentialAbility ?? null,
    reputation,
    personality: asString(raw.personality) ?? null,
    value: asNumber(raw.transfer_value),
    wage: contractObj ? asNumber(contractObj.wage) : null,
    contractStart:
      (contractObj ? asString(contractObj.start) : null) ??
      findKv(r.contract, "Start"),
    contractEnd:
      (contractObj ? asString(contractObj.end) : null) ??
      findKv(r.contract, "Expires"),
    releaseClause,
    isShortlisted: Boolean(r.shortlisted),
    isMyClub: managedUid != null && r.clubUid === managedUid,
    note: r.note ?? "",
    roles,
    attributes: {
      technical,
      mental,
      physical,
      goalkeeping,
      setPieces,
      ...(Object.keys(hidden).length > 0 ? { hidden } : {}),
    },
    traits: r.traits ?? [],
    allFields: {
      ...raw,
      _radarScores: r.radarScores,
      _info: r.info,
      _contract: r.contract,
      _reputation: r.reputation,
      _positionFamiliarity: r.positionFamiliarity,
      _potentialRange: r.potentialRange,
      _condition: r.condition,
      _sharpness: r.sharpness,
    },
  };
}

function mapSeasonCompetitionType(
  kind: string
): PlayerSeasonHistoryRowDto["competitionType"] {
  const k = kind.trim().toLowerCase();
  if (k.includes("cup")) return "cup";
  if (k.includes("cont") || k.includes("euro") || k.includes("champ")) return "continental";
  if (k.includes("int") || k.includes("nat")) return "international";
  if (k.includes("friend")) return "friendly";
  return "league";
}

function mapPitchGridToPercent(
  pitchRow: number,
  pitchCol: number,
  slotLabel: string
): { x: number; y: number } {
  // Rust tactical_ai grid: pitch_row 0 (GK) .. 4 (ST), pitch_col 0 (Left) .. 4 (Right).
  // Vertical 2D tactical pitch: x 0..100 left-to-right, y 0..100 top (attack) to bottom (GK).
  const colTable = [14, 32, 50, 68, 86];
  const rowTable = [88, 70, 50, 30, 14];
  const clampedCol = Math.min(4, Math.max(0, Math.round(pitchCol)));
  const clampedRow = Math.min(4, Math.max(0, Math.round(pitchRow)));

  const x = colTable[clampedCol];
  let y = rowTable[clampedRow];

  // Subtle tactical stagger so 4-3-3 DM sits slightly behind LCM/RCM in row 2
  const lbl = slotLabel.trim().toUpperCase();
  if (clampedRow === 2 && (lbl === "DM" || lbl === "LDM" || lbl === "RDM")) {
    y = 56;
  } else if (clampedRow === 2 && (lbl === "LCM" || lbl === "RCM")) {
    y = 45;
  } else if (clampedRow === 1 && (lbl === "LB" || lbl === "RB" || lbl === "LWB" || lbl === "RWB")) {
    y = 66;
  }

  return { x, y };
}

function normalizeFormationForRust(raw: string | undefined): string {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return "4-3-3";
  const m = /(\d-\d-\d(?:-\d)?)/.exec(trimmed);
  return m ? m[1] : trimmed;
}

function mapRustSquadPlayer(p: RustSquadPlayerDto): SquadPlayerDto {
  const unit: SquadPlayerDto["squadUnit"] =
    p.teamSlot == null || p.teamSlot === 0
      ? "senior"
      : p.teamSlot === 1
        ? "reserve"
        : "youth";
  return {
    uid: p.uid,
    uniqueId: p.uniqueId ?? null,
    name: p.name,
    position: p.position,
    positions: p.positions.length > 0 ? p.positions : [p.position],
    age: p.age ?? 0,
    ca: p.ca,
    pa: p.pa ?? null,
    condition: p.condition ?? null,
    sharpness: p.sharpness ?? null,
    morale: null,
    fatigue: null,
    injury: p.injured ? "Injured" : null,
    wage: p.wage ?? null,
    contractEnd: p.contractEnd ?? null,
    bestRole: null,
    bestRoleScore: null,
    squadUnit: unit,
  };
}

function inferPresetCategory(
  name: string,
  fields: RustCustomFieldOpDto[]
): SquadBulkPresetDto["category"] {
  const lower = name.toLowerCase();
  if (lower.includes("heal") || lower.includes("injur") || lower.includes("medic")) {
    return "medical";
  }
  if (lower.includes("moral") || lower.includes("happy") || lower.includes("jaded")) {
    return "morale";
  }
  if (
    lower.includes("contract") ||
    lower.includes("wage") ||
    fields.some((f) => f.field.startsWith("contract."))
  ) {
    return "contracts";
  }
  return "fitness";
}

function mapRustClubProfile(r: RustClubProfileDto): ClubProfileDto {
  const raw = safeParseJsonObject(r.rawJson);
  const clubObj = isRecord(raw.club) ? raw.club : {};

  // Pick latest finance row if present
  let latestFin: Record<string, unknown> = {};
  if (Array.isArray(raw.finances)) {
    let latestMonth = "";
    for (const item of raw.finances) {
      if (isRecord(item)) {
        const m = String(item.month ?? "");
        if (m >= latestMonth) {
          latestMonth = m;
          latestFin = item;
        }
      }
    }
  }

  const facObj = isRecord(raw.facilities) ? raw.facilities : clubObj;

  const stadiums: ClubProfileDto["stadiums"] = [];
  if (Array.isArray(raw.stadiums)) {
    for (const st of raw.stadiums) {
      if (isRecord(st)) {
        stadiums.push({
          name: asString(st.name) ?? r.summary.stadiumName ?? "Stadium",
          capacity:
            asNumber(st.total_capacity) ??
            asNumber(st.capacity) ??
            asNumber(st.seated_capacity) ??
            null,
          owned: Boolean(st.owned ?? true),
        });
      }
    }
  } else if (r.summary.stadiumName) {
    stadiums.push({
      name: r.summary.stadiumName,
      capacity: toIntOpt(r.summary.stadiumCapacity),
      owned: true,
    });
  }

  const sponsorships: ClubProfileDto["sponsorships"] = [];
  if (Array.isArray(raw.sponsorships)) {
    for (const sp of raw.sponsorships) {
      if (isRecord(sp)) {
        sponsorships.push({
          name: asString(sp.name) ?? asString(sp.kind) ?? "Sponsor",
          annualValue: asNumber(sp.annual_value) ?? asNumber(sp.total_value),
          expiresOn: asString(sp.end) ?? asString(sp.expires_on),
        });
      }
    }
  }

  const affiliates: ClubProfileDto["affiliates"] = [];
  if (Array.isArray(raw.affiliates)) {
    for (const af of raw.affiliates) {
      if (isRecord(af)) {
        affiliates.push({
          clubName: asString(af.club_name) ?? asString(af.name) ?? "Affiliate",
          relationship: asString(af.kind) ?? asString(af.relationship) ?? "Affiliate",
        });
      }
    }
  }

  if (r.uniqueId != null) {
    clubUniqueIdByUid.set(r.uid, r.uniqueId);
  }

  return {
    uid: r.uid,
    uniqueId: r.uniqueId ?? null,
    name: r.summary.name || r.name,
    shortName: r.summary.shortName ?? r.summary.name ?? r.name,
    nation: r.summary.nation ?? "",
    reputation: r.summary.reputation ?? null,
    finances: {
      balance: asNumber(latestFin.balance),
      transferBudget:
        asNumber(latestFin.transfer_budget_remaining) ??
        asNumber(latestFin.transfer_budget_allocated),
      wageBudget: asNumber(latestFin.wage_budget_weekly),
      monthlyIncome:
        asNumber(latestFin.total_income) ??
        asNumber(latestFin.income_excluding_transfers),
      monthlyExpense:
        asNumber(latestFin.total_expenditure) ??
        asNumber(latestFin.expenditure_excluding_transfers),
    },
    facilities: {
      training: asNumber(facObj.training_facilities) ?? asNumber(facObj.training),
      youth: asNumber(facObj.youth_facilities) ?? asNumber(facObj.youth),
      juniorCoaching: asNumber(facObj.junior_coaching),
      youthRecruitment: asNumber(facObj.youth_recruitment),
      corporate:
        asNumber(facObj.corporate_facilities_code) ?? asNumber(facObj.corporate_facilities),
    },
    stadiums,
    sponsorships,
    affiliates,
    staff: (r.staffRoster ?? []).map((s) => ({
      uid: s.uid ?? 0,
      name: s.name,
      job: s.job,
      ca: s.ca ?? null,
    })),
    note: r.note ?? "",
  };
}

function mapRustStaffProfile(r: RustStaffProfileDto): StaffProfileDto {
  const raw = safeParseJsonObject(r.rawJson);
  const sections: Record<string, Record<string, unknown>> = {};
  for (const grp of r.groups ?? []) {
    const rec: Record<string, unknown> = {};
    for (const f of grp.fields ?? []) {
      rec[f.label] = f.value;
    }
    sections[grp.title] = rec;
  }

  return {
    uid: r.uid,
    uniqueId: r.uniqueId ?? null,
    name: r.name,
    clubName: r.clubName ?? "Unemployed",
    job: r.job ?? "",
    nationality: r.nation ?? "",
    age: r.age ?? null,
    ca: r.ca ?? null,
    pa: r.pa ?? null,
    contract: {
      wage: asNumber(raw.wage),
      contractEnd: asString(raw.contract_end) ?? r.contractEnd ?? null,
      role: r.job ?? "",
    },
    sections,
  };
}

function mapRustFixtureRow(
  f: RustFixtureDto,
  clubName: string,
  clubUid: number | null,
  idx: number
): FixtureRowDto {
  const venue = normalizeVenue(f.venue);
  const isManagedHome = venue !== "away";
  const clubUniqueId = clubUid != null ? (clubUniqueIdByUid.get(clubUid) ?? null) : null;
  if (f.opponentUid != null && f.opponentUniqueId != null) {
    clubUniqueIdByUid.set(f.opponentUid, f.opponentUniqueId);
  }
  const oppUniqueId =
    f.opponentUniqueId ??
    (f.opponentUid != null ? (clubUniqueIdByUid.get(f.opponentUid) ?? null) : null);

  return {
    id: f.fixtureUid != null ? `fx-${f.fixtureUid}` : `fx-${f.date}-${idx}`,
    date: f.date,
    competition: f.competition,
    competitionDbId: f.competitionId ?? null,
    homeClub: isManagedHome ? clubName : f.opponent,
    homeClubUid: isManagedHome ? clubUid : (f.opponentUid ?? null),
    homeClubUniqueId: isManagedHome ? clubUniqueId : oppUniqueId,
    awayClub: isManagedHome ? f.opponent : clubName,
    awayClubUid: isManagedHome ? (f.opponentUid ?? null) : clubUid,
    awayClubUniqueId: isManagedHome ? oppUniqueId : clubUniqueId,
    homeGoals: isManagedHome ? (f.goalsFor ?? null) : (f.goalsAgainst ?? null),
    awayGoals: isManagedHome ? (f.goalsAgainst ?? null) : (f.goalsFor ?? null),
    played: Boolean(f.played),
    isManagedHome,
    result: normalizeMatchResult(f.resultTag, f.goalsFor, f.goalsAgainst, f.played),
  };
}

// ---------------------------------------------------------------------------
// Chat / OpenCode Provider Grouping & Entry Translation
// ---------------------------------------------------------------------------

const PROVIDER_DISPLAY_NAMES: Record<string, string> = {
  cliproxyapi: "CLIProxyAPI",
  "nexus-fireworks": "Nexus Fireworks",
  opencode: "OpenCode",
  openai: "OpenAI",
  anthropic: "Anthropic",
  google: "Google",
  gemini: "Google",
  openrouter: "OpenRouter",
  deepseek: "DeepSeek",
  xai: "xAI",
  groq: "Groq",
  fireworks: "Fireworks",
  together: "Together",
  mistral: "Mistral",
  ollama: "Ollama",
  lmstudio: "LM Studio",
  github: "GitHub Copilot",
  "github-copilot": "GitHub Copilot",
  bedrock: "AWS Bedrock",
  azure: "Azure OpenAI",
  vertex: "Google Vertex",
  cerebras: "Cerebras",
  cohere: "Cohere",
  perplexity: "Perplexity",
};

function humanizeProvider(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "OpenCode";
  const lower = trimmed.toLowerCase();
  if (PROVIDER_DISPLAY_NAMES[lower]) {
    return PROVIDER_DISPLAY_NAMES[lower];
  }
  // Preserve mixed-case brand names (e.g. "CLIProxyAPI", "OpenAI")
  if (/[A-Z]/.test(trimmed) && !/[-_]/.test(trimmed)) {
    return trimmed;
  }
  return trimmed
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => {
      const pLower = part.toLowerCase();
      if (pLower === "ai" || pLower === "api" || pLower === "cli" || pLower === "llm") {
        return pLower.toUpperCase();
      }
      return part.charAt(0).toUpperCase() + part.slice(1);
    })
    .join(" ");
}

function defaultProviderForAgent(agent: ChatAgentId): string {
  switch (agent) {
    case "claude":
      return "Anthropic";
    case "codex":
      return "OpenAI";
    case "gemini":
      return "Google";
    case "pi":
      return "Pi";
    case "custom":
      return "Custom";
    case "opencode":
    default:
      return "OpenCode";
  }
}

function parseModelOption(
  choice: RustChatOptionChoiceDto,
  agent: ChatAgentId
): ChatConfigOptionValueDto {
  let provider = choice.group ? humanizeProvider(choice.group) : undefined;
  let label = choice.label.trim() || choice.id;

  // Handle "CLIProxyAPI / GPT 6.2 Astra" or "Provider / Model Name"
  const spacedSlash = label.indexOf(" / ");
  if (spacedSlash > 0) {
    const prefix = label.slice(0, spacedSlash).trim();
    const rest = label.slice(spacedSlash + 3).trim();
    if (!provider && prefix) {
      provider = humanizeProvider(prefix);
    }
    if (rest) {
      label = rest;
    }
  } else if (label.includes("/") && !label.includes(" ")) {
    const idx = label.indexOf("/");
    const prefix = label.slice(0, idx).trim();
    const rest = label.slice(idx + 1).trim();
    if (!provider && prefix) {
      provider = humanizeProvider(prefix);
    }
    if (rest) {
      label = rest;
    }
  }

  // Fallback: extract provider from ID like "nexus-fireworks/auto"
  if (!provider && choice.id.includes("/")) {
    const prefix = choice.id.split("/")[0]?.trim();
    if (prefix) {
      provider = humanizeProvider(prefix);
    }
  }

  if (!provider) {
    provider = defaultProviderForAgent(agent);
  }

  const lowerId = `${choice.id} ${label}`.toLowerCase();
  const reasoning =
    /\b(o1|o3|o4|r1|thinking|reason|sonnet-4|opus-4|gpt-5|gpt-6|gemini-2\.5|gemini-3)\b/.test(
      lowerId
    );

  return {
    id: choice.id,
    label,
    provider,
    reasoning: reasoning || undefined,
  };
}

function mapRustConfigCategory(raw: string): ChatConfigOptionDto["category"] {
  switch (raw.trim().toLowerCase()) {
    case "model":
      return "model";
    case "thought_level":
    case "effort":
    case "reasoning":
      return "effort";
    case "speed":
      return "speed";
    default:
      return "other";
  }
}

function mapRustConfigOptions(
  options: RustChatConfigOptionDto[] | undefined,
  agent: ChatAgentId = activeChatAgent
): ChatConfigOptionDto[] {
  return (options ?? []).map((opt) => {
    const category = mapRustConfigCategory(opt.category);
    return {
      id: opt.id,
      category,
      label: opt.label,
      currentValue: opt.currentValue,
      options: (opt.options ?? []).map((choice) =>
        category === "model"
          ? parseModelOption(choice, agent)
          : {
              id: choice.id,
              label: choice.label,
              provider: choice.group ?? undefined,
            }
      ),
    };
  });
}

function mapRustChatEntry(
  raw: unknown,
  index: number,
  overrideRequestId?: string
): ChatEntryDto | null {
  if (!isRecord(raw)) return null;
  const kind = String(raw.kind ?? "").toLowerCase();
  const id = `entry-${index}`;

  switch (kind) {
    case "question":
      return { id, kind: "question", text: String(raw.text ?? "") };

    case "thought":
      return { id, kind: "thought", text: String(raw.text ?? "") };

    case "answer":
      return { id, kind: "answer", text: String(raw.text ?? "") };

    case "tools": {
      const calls: ChatToolCallDto[] = Array.isArray(raw.calls)
        ? raw.calls.filter(isRecord).map((c, ci) => {
            const st = String(c.state ?? "running").toLowerCase();
            return {
              id: String(c.id ?? `call-${index}-${ci}`),
              tool: String(c.tool ?? ""),
              title: String(c.title ?? c.tool ?? "Tool"),
              detail: String(c.detail ?? ""),
              state: st === "done" || st === "failed" ? st : "running",
            };
          })
        : [];
      return { id, kind: "tools", calls };
    }

    case "proposal": {
      const prop = isRecord(raw.proposal) ? raw.proposal : {};
      return {
        id,
        kind: "proposal",
        callId: String(raw.call ?? `prop-${index}`),
        proposal: {
          tool: String(prop.tool ?? ""),
          summary: String(prop.summary ?? ""),
          arguments: isRecord(prop.arguments) ? prop.arguments : {},
        },
      };
    }

    case "permission": {
      const reqId = overrideRequestId ?? String(raw.request ?? `perm-${index}`);
      const options: ChatPermissionOptionDto[] = Array.isArray(raw.options)
        ? raw.options.filter(isRecord).map((o) => {
            const k = String(o.kind ?? "allow_once");
            const validKind: ChatPermissionOptionDto["kind"] =
              k === "allow_always" || k === "reject_once" || k === "reject_always"
                ? k
                : "allow_once";
            return {
              id: String(o.id ?? ""),
              name: String(o.name ?? ""),
              kind: validKind,
            };
          })
        : [];

      let answer: ChatPermissionDto["answer"] = null;
      if (isRecord(raw.answer)) {
        const tag = String(raw.answer.answer ?? "");
        if (tag === "picked") {
          answer = {
            name: String(raw.answer.name ?? ""),
            allowed: Boolean(raw.answer.allowed),
          };
        } else if (tag === "cancelled") {
          answer = "cancelled";
        }
      } else if (raw.answer === "cancelled") {
        answer = "cancelled";
      }

      return {
        id,
        kind: "permission",
        permission: {
          requestId: reqId,
          tool: String(raw.tool ?? ""),
          title: String(raw.title ?? raw.tool ?? "Permission required"),
          detail: String(raw.detail ?? ""),
          options,
          answer,
        },
      };
    }

    case "foreign": {
      const st = String(raw.state ?? "attempted").toLowerCase();
      return {
        id,
        kind: "foreign",
        callId: String(raw.id ?? `foreign-${index}`),
        title: String(raw.title ?? "External tool"),
        state: st === "blocked" || st === "ran" ? st : "attempted",
      };
    }

    case "plan": {
      if (!Array.isArray(raw.steps) || raw.steps.length === 0) return null;
      const lines = raw.steps
        .filter(isRecord)
        .map((s) => {
          const st = String(s.state ?? "pending");
          const marker = st === "done" ? "[x]" : st === "active" ? "[-]" : "[ ]";
          return `${marker} ${String(s.text ?? "")}`;
        })
        .join("\n");
      return { id, kind: "thought", text: lines };
    }

    case "ended": {
      const reason = String(raw.reason ?? "done");
      return {
        id,
        kind: "ended",
        reason,
        label: asString(raw.label) ?? undefined,
      };
    }

    case "error":
      return { id, kind: "error", text: String(raw.text ?? "Unknown error") };

    default:
      return null;
  }
}

function mapRustChatState(r: RustChatStateDto): ChatSessionDto {
  const agent = (r.agentId || activeChatAgent || "opencode") as ChatAgentId;
  activeChatAgent = agent;
  const conversationId =
    r.conversationId != null ? String(r.conversationId) : `live-${agent}`;
  activeChatConversationId = conversationId;
  if (r.career) {
    activeChatCareer = r.career;
  }

  const entries: ChatEntryDto[] = [];
  (r.entries ?? []).forEach((raw, idx) => {
    const mapped = mapRustChatEntry(raw, idx);
    if (mapped) entries.push(mapped);
  });

  const agentTitle =
    agent === "opencode"
      ? "OpenCode"
      : agent.charAt(0).toUpperCase() + agent.slice(1);

  return {
    conversationId,
    title: r.title?.trim() || agentTitle,
    agent,
    sessionId:
      r.status === "ready" || r.status === "answering"
        ? (r.conversationId != null ? String(r.conversationId) : agent)
        : null,
    readOnly: true,
    proposalsEnabled: cachedPreferences?.chat.proposals ?? true,
    fogOfWar: cachedPreferences?.fogOfWar ?? false,
    configOptions: mapRustConfigOptions(r.configOptions, agent),
    availableCommands:
      Array.isArray(r.availableCommands) && r.availableCommands.length > 0
        ? r.availableCommands.map((c) => c.name)
        : ["compact", "context", "usage"],
    commandItems: Array.isArray(r.availableCommands) ? r.availableCommands : [],
    resumed: Boolean(r.resumed),
    authMethods: Array.isArray(r.authMethods) ? r.authMethods : [],
    loginHint: r.loginHint ?? null,
    entries,
    usage: r.usage ?? { used: 0, size: 200_000 },
  };
}

function mapRustAgentInfo(a: RustAgentInfoDto): ChatAgentStatusDto {
  return {
    id: a.id as ChatAgentId,
    name: a.label,
    command: a.id,
    available: Boolean(a.installed),
    version: null,
    note: a.loginHint || null,
  };
}

// ---------------------------------------------------------------------------
// Primary Command Router (`tauriCall`) — 100% coverage of all 53 ipc commands
// ---------------------------------------------------------------------------

export async function tauriCall<T>(
  cmd: string,
  args?: Record<string, unknown>
): Promise<T> {
  switch (cmd) {
    // -----------------------------------------------------------------------
    // App, Preferences & Graphics
    // -----------------------------------------------------------------------
    case "app_bootstrap": {
      // Keep cold startup snappy (<1.5s): never block Home render on TCP live probe or CLI agent discovery.
      const boot = await tauriInvoke<RustBootstrapState>("app_bootstrap");
      const liveRaw: RustLiveStatusDto | null = null;
      const agentsRaw: RustAgentInfoDto[] = [];

      registerSnapshotsInCache(boot.snapshots);
      const preferences = mapRustPrefsToTs(boot.preferences, boot.graphicsSummary);
      const { saves, careers } = mapSavesAndCareers(boot.saves, boot.careers);

      const activeSave = saves.find((s) => s.snapshotId != null) ?? saves[0] ?? null;
      const activeSnapshotId = activeSave?.snapshotId ?? boot.snapshots[0]?.id ?? null;

      if (activeSave?.careerKey) {
        activeChatCareer = activeSave.careerKey;
      }

      const dto: AppBootstrapDto = {
        appVersion: boot.version,
        catalogPath: boot.catalogPath,
        snapshotCount: boot.snapshots.length,
        preferences,
        saves,
        careers,
        snapshots: boot.snapshots,
        activeSavePath: activeSave?.path ?? null,
        activeSnapshotId,
        liveStatus: liveRaw
          ? mapRustLiveStatus(liveRaw)
          : offlineLiveStatus(preferences.bridgeAddr),
        chatAgents: agentsRaw.map(mapRustAgentInfo),
      };
      return dto as T;
    }

    case "preferences_get": {
      const res = await tauriInvoke<RustPreferencesDto>("preferences_get");
      return mapRustPrefsToTs(res) as T;
    }

    case "preferences_save": {
      const incoming = args?.preferences as PreferencesDto;
      const res = await tauriInvoke<RustPreferencesDto>("preferences_save", {
        prefs: mapTsPrefsToRust(incoming),
      });
      return mapRustPrefsToTs(res) as T;
    }

    case "graphics_rescan": {
      const customFolder = asString(args?.customFolder) ?? null;
      const res = await tauriInvoke<RustGraphicsSummaryDto>("graphics_rescan", {
        customFolder,
      });
      extractGraphicsFolders(res);
      return {
        scannedPacks: res.roots.length,
        totalAssets: res.faces + res.clubLogos + res.competitionLogos + res.flags,
        folder: res.configuredFolder,
      } as T;
    }

    case "graphics_choose_folder": {
      const res = await tauriInvoke<RustGraphicsSummaryDto>("graphics_choose_folder");
      extractGraphicsFolders(res);
      return {
        folder: res.configuredFolder,
        scannedPacks: res.roots.length,
        totalAssets: res.faces + res.clubLogos + res.competitionLogos + res.flags,
      } as T;
    }

    // -----------------------------------------------------------------------
    // Saves, Backups & Catalog
    // -----------------------------------------------------------------------
    case "saves_scan": {
      const rustSaves = await tauriInvoke<RustSaveEntryDto[]>("saves_scan");
      return mapSavesAndCareers(rustSaves) as T;
    }

    case "saves_choose_folder": {
      const folderArg = asString(args?.folder) ?? null;
      const res = await tauriInvoke<RustChooseFolderResult>("saves_choose_folder", {
        folder: folderArg,
      });
      if (!res.folder) {
        return { folder: null, saves: [], careers: [] } as T;
      }
      const mapped = mapSavesAndCareers(res.saves);
      return {
        folder: res.folder,
        saves: mapped.saves,
        careers: mapped.careers,
      } as T;
    }

    case "save_import_start": {
      const savePath = String(args?.savePath ?? "");
      await tauriInvoke<void>("save_import_start", { savePath });
      return { started: true } as T;
    }

    case "save_remove_to_trash": {
      const savePath = String(args?.savePath ?? "");
      await tauriInvoke<string>("save_remove_to_trash", { savePath });
      return { removed: true } as T;
    }

    case "save_backups_list": {
      const savePath = String(args?.savePath ?? "");
      const list = await tauriInvoke<RustBackupDto[]>("save_backups_list", { savePath });
      const mapped: SaveBackupDto[] = list.map((b) => ({
        id: b.path,
        path: b.path,
        fileName: b.fileName,
        createdAt: parseTimestampMs(b.createdAt),
        sizeBytes: b.sizeBytes,
        label: b.label ?? b.gameDate ?? null,
      }));
      return mapped as T;
    }

    case "save_backup_create": {
      const savePath = String(args?.savePath ?? "");
      const label = asString(args?.label) ?? null;
      const b = await tauriInvoke<RustBackupDto>("save_backup_create", { savePath, label });
      const mapped: SaveBackupDto = {
        id: b.path,
        path: b.path,
        fileName: b.fileName,
        createdAt: parseTimestampMs(b.createdAt),
        sizeBytes: b.sizeBytes,
        label: b.label ?? b.gameDate ?? null,
      };
      return mapped as T;
    }

    case "save_backup_restore": {
      const savePath = String(args?.savePath ?? "");
      const backupPath = String(args?.backupPath ?? "");
      const force = Boolean(args?.force ?? false);
      await tauriInvoke<string>("save_backup_restore", { savePath, backupPath, force });
      return { restored: true } as T;
    }

    case "save_edit_journals_list": {
      const savePath = asString(args?.savePath) ?? null;
      const list = await tauriInvoke<RustEditJournalDto[]>("save_edit_journals_list", {
        savePath,
      });
      const mapped: SaveEditJournalDto[] = list.map((j) => ({
        path: j.path,
        fileName: j.fileName,
        saveName: j.saveName,
        modifiedAt: j.modifiedMs,
        edits: j.edits,
        sizeBytes: j.sizeBytes,
      }));
      return mapped as T;
    }

    case "save_edit_journal_undo": {
      const journalPath = String(args?.journalPath ?? "");
      const res = await tauriInvoke<RustUndoOutcomeDto>("save_edit_journal_undo", {
        journalPath,
      });
      return {
        undone: true,
        outputPath: res.outputPath,
        restoredFields: res.restoredFields,
      } as T;
    }

    case "catalog_prune": {
      const keep = Number(args?.keepPerCareer ?? 3);
      const source = String(args?.source ?? "");
      const dryRun = Boolean(args?.dryRun ?? false);
      const res = await tauriInvoke<RustPruneResultDto>("catalog_prune", {
        source,
        keep,
        dryRun,
      });
      const mapped: CatalogPruneResultDto = {
        removedSnapshots: res.deletedCount,
        reclaimedBytes: Math.max(0, res.bytesBefore - res.bytesAfter),
      };
      return mapped as T;
    }

    // -----------------------------------------------------------------------
    // Home Dashboard
    // -----------------------------------------------------------------------
    case "dashboard_read": {
      const snapshotId = asNumber(args?.snapshotId);
      const savePath = await resolveSavePath(snapshotId, asString(args?.savePath));
      const r = await tauriInvoke<RustDashboardDto>("dashboard_read", { savePath });

      if (snapshotId != null && r.clubUid != null) {
        managedClubUidBySnapshotId.set(snapshotId, r.clubUid);
      }

      syncClubCacheSnapshot(snapshotId);
      if (r.clubUid != null && r.clubUniqueId != null) {
        clubUniqueIdByUid.set(r.clubUid, r.clubUniqueId);
      }
      const clubUniqueId =
        r.clubUniqueId ??
        (r.clubUid != null ? (clubUniqueIdByUid.get(r.clubUid) ?? null) : null);

      const form: ("W" | "D" | "L")[] = [];
      for (const fx of r.recentResults ?? []) {
        const res = normalizeMatchResult(fx.resultTag, fx.goalsFor, fx.goalsAgainst, fx.played);
        if (res) form.push(res);
      }

      let nextMatch: DashboardNextMatchDto | null = null;
      if (r.nextMatch) {
        const nm = r.nextMatch;
        if (nm.opponentUid != null && nm.opponentUniqueId != null) {
          clubUniqueIdByUid.set(nm.opponentUid, nm.opponentUniqueId);
        }
        nextMatch = {
          date: nm.date,
          competition: nm.competition,
          competitionDbId: nm.competitionId ?? null,
          opponentName: nm.opponent,
          opponentClubUid: nm.opponentUid ?? null,
          opponentClubUniqueId:
            nm.opponentUniqueId ??
            (nm.opponentUid != null ? (clubUniqueIdByUid.get(nm.opponentUid) ?? null) : null),
          venue: normalizeVenue(nm.venue),
          daysUntil: daysBetweenIso(r.inGameDate, nm.date),
        };
      }

      const injuries: DashboardInjuryDto[] = (r.squadHealth.injuredPlayers ?? []).map((inj) => ({
        playerUid: inj.playerUid ?? 0,
        uniqueId: inj.uniqueId ?? null,
        name: inj.name,
        position: inj.position ?? "",
        injury: inj.detail,
        returnEstimate: inj.returnEstimate ?? "",
      }));

      const expiringContracts: DashboardContractAlertDto[] = (r.expiringContracts ?? []).map(
        (c) => ({
          playerUid: c.playerUid,
          uniqueId: c.uniqueId ?? null,
          name: c.name,
          position: c.position ?? "",
          age: c.age ?? null,
          expiresOn: c.contractEnd,
          wage: c.wage ?? null,
        })
      );

      const recentResults: FixtureRowDto[] = (r.recentResults ?? []).map((f, i) =>
        mapRustFixtureRow(f, r.clubName ?? "", r.clubUid ?? null, i + 20_000)
      );

      const dto: DashboardDto = {
        clubName: r.clubName ?? "",
        clubUid: r.clubUid ?? null,
        clubUniqueId,
        managerName: r.managerName ?? "",
        gameDate: r.inGameDate ?? "",
        leaguePosition: r.leaguePosition ?? null,
        leagueName: r.leagueName ?? null,
        points: r.points ?? null,
        played: r.played ?? null,
        goalDifference: r.goalDifference ?? null,
        form: form.slice(0, 5),
        transferBudget: r.finances?.transferBudget ?? null,
        wageBudget: r.finances?.wageBudget ?? null,
        wageSpend: r.wageSpend ?? null,
        balance: r.finances?.balance ?? null,
        income: r.finances?.income ?? null,
        expenditure: r.finances?.expenditure ?? null,
        financeMonth: r.finances?.month ?? null,
        squadCount: r.squadHealth?.firstTeam || r.squadHealth?.total || 0,
        averageAge: r.squadHealth?.avgAge ?? 0,
        averageCa: r.squadHealth?.avgCa ?? null,
        loanedIn: r.squadHealth?.loanedIn ?? 0,
        loanedOut: r.squadHealth?.loanedOut ?? 0,
        suspended: r.squadHealth?.suspended ?? 0,
        nextMatch,
        recentResults,
        signals: r.signals ?? [],
        expiringContracts,
        injuries,
        shortlistCount: r.shortlistCount ?? 0,
        unreadInboxCount: 0,
      };
      return dto as T;
    }

    // -----------------------------------------------------------------------
    // Players, Profiles, History, Progression, Notes, Shortlist, Edits, Filters
    // -----------------------------------------------------------------------
    case "players_query": {
      const params = args?.params as PlayersQueryParams;
      const req = mapPlayersQueryParamsToRust(params);
      const res = await tauriInvoke<RustPlayersQueryRes>("players_query", { req });
      managedClubUidBySnapshotId.set(params.snapshotId, res.managedClubUid ?? null);

      const rows = res.rows.map((r) =>
        mapRustPlayerSummary(r, params.snapshotId, res.managedClubUid ?? null, params.roleCode)
      );

      const dto: PlayersQueryResultDto = {
        total: res.filtered,
        rows,
        managedClubUid: res.managedClubUid ?? null,
      };
      return dto as T;
    }

    case "player_profile_get": {
      const snapshotId = Number(args?.snapshotId);
      const uid = Number(args?.uid);
      const ordinal = ordinalByPlayerKey.get(`${snapshotId}:${uid}`) ?? -1;
      const res = await tauriInvoke<RustPlayerProfileDto>("player_profile_get", {
        saveId: snapshotId,
        ordinal,
        uid,
      });
      return mapRustPlayerProfile(res) as T;
    }

    case "player_history_get": {
      const snapshotId = Number(args?.snapshotId);
      const uid = Number(args?.uid);
      const res = await tauriInvoke<RustSeasonHistoryDto[]>("player_history_get", {
        saveId: snapshotId,
        uid,
      });
      const rows: PlayerSeasonHistoryRowDto[] = res.map((s) => ({
        season: s.season != null ? String(s.season) : "",
        clubName: s.club ?? "",
        competitionType: mapSeasonCompetitionType(s.kind),
        appearances: s.appearances ?? null,
        subAppearances: null,
        goals: s.goals ?? null,
        assists: s.assists ?? null,
        avgRating: s.rating ?? null,
      }));
      const dto: PlayerHistoryDto = {
        available: rows.length > 0,
        rows,
      };
      return dto as T;
    }

    case "player_progression_get": {
      const careerKey = String(args?.careerKey ?? "");
      const uid = Number(args?.uid);
      const res = await tauriInvoke<RustProgressionPointDto[]>("player_progression_get", {
        career: careerKey,
        uid,
      });
      const dto: PlayerProgressionDto = {
        points: res.map((p) => ({
          snapshotId: p.saveId,
          gameDate: p.gameDate ?? p.importedAt,
          ca: p.currentAbility ?? null,
          pa: p.potentialAbility ?? null,
          value: p.transferValue ?? null,
          keyAttributes: p.attributes ?? {},
        })),
      };
      return dto as T;
    }

    case "player_note_save": {
      await tauriInvoke<void>("player_note_save", {
        career: String(args?.careerKey ?? ""),
        uid: Number(args?.uid),
        note: String(args?.note ?? ""),
      });
      return { saved: true } as T;
    }

    case "player_shortlist_toggle": {
      const shortlisted = await tauriInvoke<boolean>("player_shortlist_toggle", {
        career: String(args?.careerKey ?? ""),
        uid: Number(args?.uid),
      });
      return { shortlisted: Boolean(shortlisted) } as T;
    }

    case "player_edit_apply": {
      const patch = args?.patch as PlayerEditPatchDto;
      const changes: { field: string; value: number }[] = [];

      if (patch.ca != null) {
        changes.push({ field: "ability.current", value: Math.max(0, Math.round(patch.ca)) });
      }
      if (patch.pa != null) {
        changes.push({ field: "ability.potential", value: Math.max(0, Math.round(patch.pa)) });
      }
      if (patch.wage != null) {
        changes.push({ field: "contract.wage", value: Math.max(0, Math.round(patch.wage)) });
      }
      if (patch.contractEnd) {
        const packed = packIsoDateYyyymmdd(patch.contractEnd);
        if (packed != null) {
          changes.push({ field: "contract.end", value: packed });
        }
      }
      if (patch.condition != null) {
        const scaled = patch.condition <= 100 ? Math.round(patch.condition * 100) : Math.round(patch.condition);
        changes.push({ field: "condition", value: Math.min(10_000, Math.max(0, scaled)) });
      }
      if (patch.sharpness != null) {
        const scaled = patch.sharpness <= 100 ? Math.round(patch.sharpness * 100) : Math.round(patch.sharpness);
        changes.push({ field: "match_sharpness", value: Math.min(10_000, Math.max(0, scaled)) });
      }
      if (patch.morale != null) {
        changes.push({
          field: "morale",
          value: Math.min(20, Math.max(1, Math.round(patch.morale))),
        });
      }
      if (patch.healInjury) {
        changes.push({ field: "condition", value: 10_000 });
        changes.push({ field: "match_sharpness", value: 10_000 });
      }
      if (patch.attributes) {
        for (const [k, v] of Object.entries(patch.attributes)) {
          if (typeof v === "number" && Number.isFinite(v)) {
            const fieldName = k.startsWith("attribute.") ? k : `attribute.${toSnakeCase(k)}`;
            changes.push({ field: fieldName, value: Math.min(20, Math.max(1, Math.round(v))) });
          }
        }
      }
      if (Array.isArray(patch.fields)) {
        for (const item of patch.fields) {
          if (item.field && typeof item.value === "number" && Number.isFinite(item.value)) {
            changes.push({ field: item.field, value: Math.max(0, Math.round(item.value)) });
          }
        }
      }

      const res = await tauriInvoke<RustEditOutcomeDto>("player_edit_apply", {
        savePath: patch.savePath,
        uid: Math.round(patch.playerUid),
        changes,
        allowBorrowed: Boolean(patch.allowBorrowed),
      });
      return {
        applied: res.edits > 0 || Boolean(res.outputPath),
        backupPath: res.outputPath,
      } as T;
    }

    case "players_export_csv": {
      const params = args?.params as PlayersQueryParams;
      const req = mapPlayersQueryParamsToRust(params);
      const csv = await tauriInvoke<string>("players_export_csv", { req });
      const lines = csv.trim().split("\n");
      const rowCount = Math.max(0, lines.length - 1);
      const fileName = `scoutr-players-${params.snapshotId}.csv`;

      // Trigger client download so exported CSV reaches the user immediately
      if (typeof document !== "undefined" && typeof URL !== "undefined") {
        const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = fileName;
        a.click();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      }

      return { path: fileName, rowCount } as T;
    }

    case "saved_filters_list": {
      const kind = asString(args?.kind);
      const list = await tauriInvoke<RustSavedFilterDto[]>("saved_filters_list");
      const mapped: SavedFilterDto[] = list.map((f) => ({
        id: f.name,
        name: f.name,
        kind: "players",
        params: {
          ...(f.search ? { search: f.search } : {}),
          ...(f.club ? { club: f.club } : {}),
          ...(f.position ? { position: f.position } : {}),
          ...(toIntOpt(f.minCa) != null ? { minCa: toIntOpt(f.minCa) } : {}),
          ...(toIntOpt(f.maxCa) != null ? { maxCa: toIntOpt(f.maxCa) } : {}),
          ...(toIntOpt(f.minPa) != null ? { minPa: toIntOpt(f.minPa) } : {}),
          ...(toIntOpt(f.maxPa) != null ? { maxPa: toIntOpt(f.maxPa) } : {}),
          ...(toIntOpt(f.minAge) != null ? { minAge: toIntOpt(f.minAge) } : {}),
          ...(toIntOpt(f.maxAge) != null ? { maxAge: toIntOpt(f.maxAge) } : {}),
          ...(toIntOpt(f.maxWage) != null ? { maxWage: toIntOpt(f.maxWage) } : {}),
          ...(toIntOpt(f.maxValue) != null ? { maxValue: toIntOpt(f.maxValue) } : {}),
          myClubOnly: f.myClubOnly,
          shortlistedOnly: f.shortlistOnly,
        },
        createdAt: 0,
      }));
      return (kind && kind !== "players" ? [] : mapped) as T;
    }

    case "saved_filter_save": {
      const f = args?.filter as Omit<SavedFilterDto, "id" | "createdAt"> & { id?: string };
      const p = f.params ?? {};
      const rustFilter: RustSavedFilterDto = {
        name: f.name,
        search: String(p.search ?? ""),
        club: String(p.club ?? ""),
        position: String(p.position ?? ""),
        minCa: p.minCa != null ? String(p.minCa) : "",
        maxCa: p.maxCa != null ? String(p.maxCa) : "",
        minPa: p.minPa != null ? String(p.minPa) : "",
        maxPa: p.maxPa != null ? String(p.maxPa) : "",
        minAge: p.minAge != null ? String(p.minAge) : "",
        maxAge: p.maxAge != null ? String(p.maxAge) : "",
        maxWage: p.maxWage != null ? String(p.maxWage) : "",
        contractBefore: String(p.contractBefore ?? ""),
        maxValue: p.maxValue != null ? String(p.maxValue) : "",
        minFamiliarity: String(p.minFamiliarity ?? ""),
        myClubOnly: Boolean(p.myClubOnly),
        shortlistOnly: Boolean(p.shortlistedOnly ?? p.shortlistOnly),
      };
      await tauriInvoke<void>("saved_filter_save", { filter: rustFilter });
      const saved: SavedFilterDto = {
        id: f.name,
        name: f.name,
        kind: f.kind,
        params: f.params,
        createdAt: Date.now(),
      };
      return saved as T;
    }

    case "saved_filter_delete": {
      await tauriInvoke<void>("saved_filter_delete", {
        name: String(args?.id ?? ""),
      });
      return { deleted: true } as T;
    }

    // -----------------------------------------------------------------------
    // Clubs & Staff Catalog
    // -----------------------------------------------------------------------
    case "clubs_query": {
      const params = args?.params as ClubsQueryParams;
      const sortMap: Record<string, string> = {
        name: "Name",
        shortName: "Short name",
        nation: "Nation id",
        reputation: "Reputation",
      };
      const res = await tauriInvoke<RustCatalogQueryRes>("clubs_query", {
        saveId: params.snapshotId,
        search: params.search ?? "",
        nation: params.nation?.trim() || null,
        gender: params.gender && params.gender !== "all" ? params.gender : null,
        sortBy: params.sortBy ? (sortMap[params.sortBy] ?? params.sortBy) : null,
        sortDir: params.sortDir ?? null,
        offset: params.offset ?? 0,
        limit: params.limit ?? 100,
      });

      const rows: ClubRowDto[] = res.rows.map((r) => {
        if (r.uniqueId != null) {
          clubUniqueIdByUid.set(r.uid, r.uniqueId);
        }
        const ex = isRecord(r.extra) ? r.extra : {};
        return {
          uid: r.uid,
          uniqueId: r.uniqueId ?? null,
          name: r.cells[0] ?? "",
          shortName: r.cells[1] ?? r.cells[0] ?? "",
          nation: r.cells[2] ?? "",
          gender: asString(ex.gender),
          reputation: toIntOpt(r.cells[3]),
          balance: asNumber(ex.balance),
          transferBudget: asNumber(ex.transferBudget),
          wageBudget: asNumber(ex.wageBudget),
          stadiumName: asString(ex.stadiumName),
          stadiumCapacity: asNumber(ex.stadiumCapacity),
        };
      });

      const dto: ClubsQueryResultDto = {
        total: res.filtered,
        rows,
      };
      return dto as T;
    }

    case "club_profile_get": {
      const res = await tauriInvoke<RustClubProfileDto>("club_profile_get", {
        saveId: Number(args?.snapshotId),
        uid: Number(args?.uid),
      });
      return mapRustClubProfile(res) as T;
    }

    case "club_note_save": {
      await tauriInvoke<void>("club_note_save", {
        career: String(args?.careerKey ?? ""),
        uid: Number(args?.uid),
        note: String(args?.note ?? ""),
      });
      return { saved: true } as T;
    }

    case "staff_query": {
      const params = args?.params as StaffQueryParams;
      const sortMap: Record<string, string> = {
        name: "Name",
        clubName: "Club",
        job: "Job",
        age: "Age",
        ca: "CA",
        pa: "PA",
      };
      const res = await tauriInvoke<RustCatalogQueryRes>("staff_query", {
        saveId: params.snapshotId,
        search: params.search?.trim() ?? "",
        club: params.club?.trim() || null,
        job: params.job?.trim() || null,
        sortBy: params.sortBy ? (sortMap[params.sortBy] ?? params.sortBy) : null,
        sortDir: params.sortDir ?? null,
        offset: params.offset ?? 0,
        limit: params.limit ?? 100,
      });

      const rows: StaffRowDto[] = res.rows.map((r) => {
        ordinalByStaffKey.set(`${params.snapshotId}:${r.uid}`, r.ordinal);
        const ex = isRecord(r.extra) ? r.extra : {};
        return {
          uid: r.uid,
          ordinal: r.ordinal,
          uniqueId: r.uniqueId ?? null,
          name: r.cells[0] ?? "",
          clubUid: r.clubUid ?? null,
          clubName: r.cells[1] ?? "",
          job: r.cells[2] ?? "",
          nationality: asString(ex.nation) ?? "",
          age: toIntOpt(r.cells[3]),
          ca: toIntOpt(r.cells[4]),
          pa: toIntOpt(r.cells[5]),
          wage: asNumber(ex.wage),
          contractEnd: asString(ex.contractEnd),
        };
      });

      const dto: StaffQueryResultDto = {
        total: res.filtered,
        rows,
      };
      return dto as T;
    }

    case "staff_profile_get": {
      const snapshotId = Number(args?.snapshotId);
      const uid = Number(args?.uid);
      const ordinal = ordinalByStaffKey.get(`${snapshotId}:${uid}`) ?? 0;
      const res = await tauriInvoke<RustStaffProfileDto>("staff_profile_get", {
        saveId: snapshotId,
        ordinal,
        uid,
      });
      return mapRustStaffProfile(res) as T;
    }

    // -----------------------------------------------------------------------
    // Squad & Tactics
    // -----------------------------------------------------------------------
    case "squad_read": {
      const snapshotId = asNumber(args?.snapshotId);
      const clubUid = asNumber(args?.clubUid);
      const savePath = await resolveSavePath(snapshotId);
      const r = await tauriInvoke<RustSquadDto>("squad_read", {
        savePath,
        clubUid: clubUid != null ? Math.round(clubUid) : null,
      });

      syncClubCacheSnapshot(snapshotId);
      if (r.clubUniqueId != null) {
        clubUniqueIdByUid.set(r.clubUid, r.clubUniqueId);
      }
      const dto: SquadDto = {
        clubUid: r.clubUid,
        clubUniqueId: r.clubUniqueId ?? clubUniqueIdByUid.get(r.clubUid) ?? null,
        clubName: r.clubName,
        formation: r.formation ?? "4-3-3",
        players: (r.rows ?? []).map(mapRustSquadPlayer),
      };
      return dto as T;
    }

    case "squad_best_xi": {
      const snapshotId = asNumber(args?.snapshotId);
      const clubUid = asNumber(args?.clubUid);
      const formation = normalizeFormationForRust(asString(args?.formation) ?? undefined);
      const savePath = await resolveSavePath(snapshotId);
      const r = await tauriInvoke<RustBestXiDto>("squad_best_xi", {
        savePath,
        formation,
        firstTeamOnly: Boolean(args?.firstTeamOnly ?? false),
        clubUid: clubUid != null ? Math.round(clubUid) : null,
      });

      const starters: BestXiSlotDto[] = (r.starters ?? []).map((s) => {
        const { x, y } = mapPitchGridToPercent(s.pitchRow, s.pitchCol, s.slotLabel);
        const player: SquadPlayerDto = {
          uid: s.playerUid,
          uniqueId: s.uniqueId ?? null,
          name: s.playerName,
          position: s.naturalPosition,
          positions: [s.naturalPosition],
          age: s.age ?? 0,
          ca: s.ca ?? null,
          pa: null,
          condition: null,
          sharpness: null,
          morale: null,
          fatigue: null,
          injury: s.injured ? "Injured" : null,
          wage: null,
          contractEnd: null,
          bestRole: s.roleCode,
          bestRoleScore: s.score,
          squadUnit: "senior",
        };
        return {
          slot: s.slotLabel,
          role: s.roleName || s.roleCode,
          x,
          y,
          player,
          suitability: s.score,
        };
      });

      const bench: SquadPlayerDto[] = (r.bench ?? []).map((b) => ({
        uid: b.playerUid,
        uniqueId: b.uniqueId ?? null,
        name: b.playerName,
        position: b.naturalPosition,
        positions: [b.naturalPosition],
        age: b.age ?? 0,
        ca: b.ca ?? null,
        pa: null,
        condition: null,
        sharpness: null,
        morale: null,
        fatigue: null,
        injury: b.injured ? "Injured" : null,
        wage: null,
        contractEnd: null,
        bestRole: b.bestRoleCode,
        bestRoleScore: b.bestScore,
        squadUnit: "senior",
      }));

      const dto: SquadBestXiDto = {
        formation: r.formation,
        averageScore: r.averageRating,
        starters,
        bench,
      };
      return dto as T;
    }

    case "squad_writable_fields": {
      const list = await tauriInvoke<WritableFieldSpecDto[]>("squad_writable_fields");
      return list as T;
    }

    case "squad_bulk_presets": {
      const list = await tauriInvoke<RustBulkPresetDto[]>("squad_bulk_presets");
      const mapped: SquadBulkPresetDto[] = list.map((p) => {
        const desc = p.fields
          .map((f) => {
            const sym = f.op === "add" ? "+=" : f.op === "at_least" ? ">=" : "=";
            return `${f.field} ${sym} ${f.value}`;
          })
          .join(", ");
        return {
          id: p.name,
          name: p.name,
          description: desc || "Bulk squad edit preset",
          category: inferPresetCategory(p.name, p.fields),
          destructive: true,
          builtin: p.builtin,
          fields: (p.fields ?? []).map((f) => ({
            field: f.field,
            op: (f.op === "at_least" || f.op === "add" ? f.op : "set") as CustomFieldOpDto["op"],
            value: Number(f.value),
          })),
        };
      });
      return mapped as T;
    }

    case "squad_bulk_preset_save": {
      const name = String(args?.name ?? "");
      const fields = Array.isArray(args?.fields) ? (args.fields as CustomFieldOpDto[]) : [];
      const list = await tauriInvoke<RustBulkPresetDto[]>("squad_bulk_preset_save", { name, fields });
      const mapped: SquadBulkPresetDto[] = list.map((p) => {
        const desc = p.fields
          .map((f) => {
            const sym = f.op === "add" ? "+=" : f.op === "at_least" ? ">=" : "=";
            return `${f.field} ${sym} ${f.value}`;
          })
          .join(", ");
        return {
          id: p.name,
          name: p.name,
          description: desc || "Bulk squad edit preset",
          category: inferPresetCategory(p.name, p.fields),
          destructive: true,
          builtin: p.builtin,
          fields: (p.fields ?? []).map((f) => ({
            field: f.field,
            op: (f.op === "at_least" || f.op === "add" ? f.op : "set") as CustomFieldOpDto["op"],
            value: Number(f.value),
          })),
        };
      });
      return mapped as T;
    }

    case "squad_bulk_preset_delete": {
      const name = String(args?.name ?? "");
      const list = await tauriInvoke<RustBulkPresetDto[]>("squad_bulk_preset_delete", { name });
      const mapped: SquadBulkPresetDto[] = list.map((p) => {
        const desc = p.fields
          .map((f) => {
            const sym = f.op === "add" ? "+=" : f.op === "at_least" ? ">=" : "=";
            return `${f.field} ${sym} ${f.value}`;
          })
          .join(", ");
        return {
          id: p.name,
          name: p.name,
          description: desc || "Bulk squad edit preset",
          category: inferPresetCategory(p.name, p.fields),
          destructive: true,
          builtin: p.builtin,
          fields: (p.fields ?? []).map((f) => ({
            field: f.field,
            op: (f.op === "at_least" || f.op === "add" ? f.op : "set") as CustomFieldOpDto["op"],
            value: Number(f.value),
          })),
        };
      });
      return mapped as T;
    }

    case "squad_bulk_apply": {
      const rawUids = Array.isArray(args?.playerUids)
        ? (args.playerUids as unknown[])
            .map((v) => Number(v))
            .filter((n) => Number.isFinite(n) && n > 0)
        : [];
      const customFields =
        Array.isArray(args?.customFields) && args.customFields.length > 0
          ? (args.customFields as CustomFieldOpDto[])
          : null;
      const res = await tauriInvoke<RustEditOutcomeDto>("squad_bulk_apply", {
        savePath: String(args?.savePath ?? ""),
        presetName: String(args?.presetId ?? ""),
        firstTeamOnly: Boolean(args?.firstTeamOnly ?? false),
        playerUids: rawUids.length > 0 ? rawUids : null,
        customFields,
        allowBorrowed: Boolean(args?.allowBorrowed ?? false),
      });
      return {
        applied: res.edits > 0 || Boolean(res.outputPath),
        affectedCount: res.players,
        outputPath: res.outputPath,
        journalPath: res.journalPath ?? undefined,
        edits: res.edits,
      } as T;
    }

    // -----------------------------------------------------------------------
    // Fixtures, Compare, Tables & NewGens
    // -----------------------------------------------------------------------
    case "fixtures_read": {
      const snapshotId = asNumber(args?.snapshotId);
      const savePath = await resolveSavePath(snapshotId);
      const r = await tauriInvoke<RustFixturesDto>("fixtures_read", { savePath });
      const clubName = r.clubName ?? "";
      const clubUid = r.clubUid ?? null;
      syncClubCacheSnapshot(snapshotId);
      if (clubUid != null && r.clubUniqueId != null) {
        clubUniqueIdByUid.set(clubUid, r.clubUniqueId);
      }

      const dto: FixturesDto = {
        clubName,
        upcoming: (r.upcoming ?? []).map((f, i) => mapRustFixtureRow(f, clubName, clubUid, i)),
        recent: (r.played ?? []).map((f, i) => mapRustFixtureRow(f, clubName, clubUid, i + 10_000)),
      };
      return dto as T;
    }

    case "compare_snapshots": {
      const oldId = Number(args?.leftSnapshotId);
      const newId = Number(args?.rightSnapshotId);
      const entityFilter = asString(args?.entityKind)?.toLowerCase() ?? null;
      const diff = await tauriInvoke<RustSnapshotDiffDto>("compare_snapshots", {
        oldId,
        newId,
      });

      let totalChanges = 0;
      const changes: CompareChangeDto[] = [];

      for (const tbl of diff.tables ?? []) {
        const entityKind: CompareChangeDto["entityKind"] =
          tbl.table === "players"
            ? "player"
            : tbl.table === "clubs"
              ? "club"
              : tbl.table === "staff"
                ? "staff"
                : "other";
        if (entityFilter && entityFilter !== "all" && entityKind !== entityFilter) {
          continue;
        }
        const tableDelta = tbl.added + tbl.removed + tbl.keysChanged;
        totalChanges += tableDelta;
        if (tableDelta > 0 || tbl.oldRows !== tbl.newRows) {
          changes.push({
            entityKind,
            uid: changes.length + 1,
            uniqueId: null,
            name: tbl.label || tbl.table,
            field: `+${tbl.added} / -${tbl.removed} / ~${tbl.keysChanged}`,
            before: `${tbl.oldRows} rows`,
            after: `${tbl.newRows} rows`,
            delta: tbl.newRows - tbl.oldRows,
          });
        }
      }

      const tables: CompareTableSummaryDto[] = (diff.tables ?? []).map((tbl) => ({
        table: tbl.table,
        label: tbl.label || tbl.table,
        key: tbl.key ?? [],
        comparable: Boolean(tbl.comparable),
        oldRows: tbl.oldRows,
        newRows: tbl.newRows,
        unchanged: tbl.unchanged,
        added: tbl.added,
        removed: tbl.removed,
        keysAdded: tbl.keysAdded,
        keysRemoved: tbl.keysRemoved,
        keysChanged: tbl.keysChanged,
      }));

      const dto: CompareSnapshotsDto = {
        leftSnapshotId: diff.old.id,
        rightSnapshotId: diff.new.id,
        leftDate: diff.old.gameDate ?? diff.old.importedAt,
        rightDate: diff.new.gameDate ?? diff.new.importedAt,
        totalChanges,
        changes,
        tables,
      };
      return dto as T;
    }

    case "compare_table_rows": {
      const oldId = Number(args?.leftSnapshotId);
      const newId = Number(args?.rightSnapshotId);
      const table = String(args?.table ?? "");
      const limit = Number(args?.limit ?? 100);
      const rows = await tauriInvoke<RustRowDiffDto[]>("compare_table_rows", {
        oldId,
        newId,
        table,
        limit,
      });
      const mapped: CompareRowDiffDto[] = rows.map((r) => ({
        key: r.key,
        name: r.name,
        change: r.change,
        fields: r.fields,
      }));
      return mapped as T;
    }

    case "tables_list": {
      const snapshotId = asNumber(args?.snapshotId);
      const list = await tauriInvoke<RustTableMetaDto[]>("tables_list", {
        saveId: snapshotId != null ? Math.round(snapshotId) : null,
      });
      const mapped: CatalogTableSummaryDto[] = list.map((t) => ({
        name: t.name,
        rowCount: t.rowCount ?? 0,
        compressedBytes: t.compressedBytes ?? 0,
        columns: t.columns ?? [],
      }));
      return mapped as T;
    }

    case "player_edit_fields": {
      const saveId = Number(args?.snapshotId);
      const uid = Number(args?.uid);
      const fields = await tauriInvoke<PlayerEditFieldDto[]>("player_edit_fields", { saveId, uid });
      return fields as T;
    }

    case "player_edit_apply_fields": {
      const savePath = String(args?.savePath ?? "");
      const uid = Number(args?.uid);
      const changes = Array.isArray(args?.changes) ? args.changes : [];
      const allowBorrowed = Boolean(args?.allowBorrowed ?? false);
      const res = await tauriInvoke<RustEditOutcomeDto>("player_edit_apply", {
        savePath,
        uid,
        changes,
        allowBorrowed,
      });
      return {
        applied: res.edits > 0,
        backupPath: res.outputPath,
        outputPath: res.outputPath,
        journalPath: res.journalPath ?? undefined,
        edits: res.edits,
      } as T;
    }

    case "player_shortlist_sync_live": {
      const career = String(args?.careerKey ?? "");
      const saveId = Number(args?.snapshotId);
      const res = await tauriInvoke<{ liveCount: number; matched: number; added: number }>(
        "player_shortlist_sync_live",
        { career, saveId }
      );
      return res as T;
    }

    case "table_seasons": {
      const snapshotId = asNumber(args?.snapshotId);
      const savePath = await resolveSavePath(snapshotId);
      const table = String(args?.tableName ?? "");
      const years = await tauriInvoke<number[]>("table_seasons", { savePath, table });
      return years as T;
    }

    case "table_read": {
      const snapshotId = asNumber(args?.snapshotId);
      const savePath = await resolveSavePath(snapshotId);
      const table = String(args?.tableName ?? "");
      const offset = Number(args?.offset ?? 0);
      const limit = Number(args?.limit ?? 100);
      const search = asString(args?.search)?.trim() || null;
      const season = args?.season != null ? Number(args.season) : null;

      const page = await tauriInvoke<RustTablePageDto>("table_read", {
        savePath,
        table,
        offset,
        limit,
        search,
        season,
      });

      const dto: TableReadResultDto = {
        tableName: page.table,
        totalRows: page.total,
        offset: page.offset,
        columns: page.columns ?? [],
        rows: page.rows ?? [],
        summary: page.summary,
      };
      return dto as T;
    }

    case "fixture_match_stats_read": {
      const snapshotId = asNumber(args?.snapshotId);
      const savePath = await resolveSavePath(snapshotId);
      const matchDate = String(args?.matchDate ?? "");
      const opponentName = asString(args?.opponentName) ?? null;
      const rows = await tauriInvoke<FixtureMatchStatDto[]>("fixture_match_stats_read", {
        savePath,
        matchDate,
        opponentName,
      });
      return rows as T;
    }

    case "competitions_read": {
      const snapshotId = asNumber(args?.snapshotId);
      const savePath = await resolveSavePath(snapshotId);
      const overview = await tauriInvoke<CompetitionsOverviewDto>("competitions_read", {
        savePath,
      });
      return overview as T;
    }

    case "newgen_discover_packs": {
      const list = await tauriInvoke<DiscoveredPackDto[]>("newgen_discover_packs");
      return list as T;
    }

    case "newgen_choose_manifest": {
      const p = await tauriInvoke<string | null>("newgen_choose_manifest");
      return p as T;
    }

    case "newgen_choose_pack": {
      const p = await tauriInvoke<string | null>("newgen_choose_pack");
      return p as T;
    }

    case "newgen_choose_face": {
      const packPath = String(args?.packPath ?? "");
      const rel = await tauriInvoke<string | null>("newgen_choose_face", { packPath });
      return rel as T;
    }

    case "newgen_scan": {
      const res = await tauriInvoke<NewGenScanDto>("newgen_scan", {
        snapshotId: Number(args?.snapshotId),
        packPath: String(args?.packPath ?? ""),
        manifestPath: String(args?.manifestPath ?? ""),
        offset: Number(args?.offset ?? 0),
        limit: Number(args?.limit ?? 50),
      });
      return res as T;
    }

    case "newgen_team_rows": {
      const res = await tauriInvoke<NewGenTeamCoverageDto[]>("newgen_team_rows", {
        snapshotId: Number(args?.snapshotId),
        packPath: String(args?.packPath ?? ""),
        manifestPath: String(args?.manifestPath ?? ""),
        clubUid: args?.clubUid != null ? Number(args.clubUid) : null,
      });
      return res as T;
    }

    case "newgen_plan": {
      const res = await tauriInvoke<NewGenPlanDto>("newgen_plan", {
        snapshotId: Number(args?.snapshotId),
        packPath: String(args?.packPath ?? ""),
        manifestPath: String(args?.manifestPath ?? ""),
        mutation: String(args?.mutation ?? ""),
        uniqueId: args?.uniqueId != null ? Number(args.uniqueId) : null,
        face: asString(args?.face) ?? null,
        replace: Boolean(args?.replace ?? false),
      });
      return res as T;
    }

    case "newgen_apply": {
      const res = await tauriInvoke<NewGenApplyOutcomeDto>("newgen_apply", {
        planId: String(args?.planId ?? ""),
        activate: args?.activate != null ? Boolean(args.activate) : null,
      });
      return res as T;
    }

    case "newgen_reveal_pack": {
      const res = await tauriInvoke<{ opened: string }>("newgen_reveal_pack", {
        packPath: String(args?.packPath ?? ""),
      });
      return res as T;
    }

    case "chat_authenticate": {
      const methodId = String(args?.methodId ?? "");
      await tauriInvoke<void>("chat_authenticate", { methodId });
      return { ok: true } as T;
    }

    case "newgens_read": {
      const snapshotId = Number(args?.snapshotId);
      const search = String(args?.search ?? "").trim().toLowerCase();
      const limit = Math.min(500, Math.max(1, Number(args?.limit ?? 200)));
      const savePath = await resolveSavePath(snapshotId);

      const ngMeta = await tauriInvoke<{
        faceUniqueIds?: number[];
        rows?: Array<{
          uid: number;
          uniqueId: number | null;
          name: string;
          clubName: string;
          nationality: string;
          position: string;
          age: number;
          ca: number | null;
          pa: number | null;
          hasFace: boolean;
        }>;
      }>("newgens_read", { savePath });

      const allNewgens = Array.isArray(ngMeta?.rows) ? ngMeta.rows : [];
      const filtered = search
        ? allNewgens.filter(
            (r) =>
              r.name.toLowerCase().includes(search) ||
              r.clubName.toLowerCase().includes(search) ||
              r.nationality.toLowerCase().includes(search) ||
              r.position.toLowerCase().includes(search)
          )
        : allNewgens;

      filtered.sort((a, b) => (b.pa ?? b.ca ?? 0) - (a.pa ?? a.ca ?? 0));

      const rows: NewGenRowDto[] = filtered.slice(0, limit).map((r) => ({
        uid: r.uid,
        uniqueId: r.uniqueId ?? null,
        name: r.name,
        clubName: r.clubName || "Free Agent",
        nationality: r.nationality || "",
        position: r.position || "",
        age: r.age ?? 0,
        ca: r.ca ?? null,
        pa: r.pa ?? null,
        intakeYear: null,
        personality: null,
        hasFace: Boolean(r.hasFace),
      }));

      const dto: NewGensDto = {
        total: filtered.length,
        rows,
      };
      return dto as T;
    }

    // -----------------------------------------------------------------------
    // Live Game Manage
    // -----------------------------------------------------------------------
    case "manage_catalog": {
      const specs = await tauriInvoke<RustManageActionSpecDto[]>("manage_catalog");
      const mapped: ManageToolDto[] = specs.map((s) => {
        const backend = (s.backend ?? "game") as ManageToolDto["backend"];
        return {
        name: s.name,
        title: s.title,
        category: s.domainLabel || s.domain,
        domain: s.domain,
        domainLabel: s.domainLabel,
        backend,
        description: s.description,
        mutating: !s.readOnly || s.requiresApply,
        destructive: Boolean(s.destructive),
        hasExpectGuard: Boolean(s.hasExpectGuard),
        requiresLive: backend === "game" || backend === "desktop",
        params: (s.params ?? []).map((p) => ({
          name: p.name,
          type: mapManageParamType(p.kind),
          required: Boolean(p.required),
          description: p.description,
          enumValues: p.enumValues.length > 0 ? p.enumValues : undefined,
          defaultValue: p.defaultValue ?? undefined,
        })),
        };
      });
      return mapped as T;
    }

    case "manage_live_probe": {
      const res = await tauriInvoke<RustLiveStatusDto>("manage_live_probe");
      return mapRustLiveStatus(res) as T;
    }

    case "manage_action_run": {
      const action = String(args?.tool ?? "");
      const actionArgs = (args?.args as Record<string, unknown>) ?? {};
      const preview = args?.preview !== false;
      const res = await tauriInvoke<RustActionRunDto>("manage_action_run", {
        action,
        args: actionArgs,
        apply: !preview,
      });
      const dto: ManageActionResultDto = {
        ok: Boolean(res.ok),
        tool: res.action,
        preview: !res.applied,
        summary: res.ok
          ? `${res.title} (${Math.round(res.ms)} ms)`
          : (res.error?.message ?? "Action failed"),
        payload: res.data ?? null,
        error: res.error
          ? [res.error.message, res.error.nextStep].filter(Boolean).join(" — ")
          : undefined,
      };
      return dto as T;
    }

    case "manage_doctor": {
      const list = await tauriInvoke<RustDoctorCheckDto[]>("manage_doctor");
      const checks: ManageDoctorCheckDto[] = list.map((c) => {
        const st = c.status.trim().toLowerCase();
        return {
          name: c.name,
          status: st === "ok" ? "ok" : st === "warn" ? "warn" : "error",
          detail: [c.detail, c.nextStep].filter(Boolean).join(" — "),
        };
      });
      const dto: ManageDoctorDto = {
        healthy: checks.every((c) => c.status !== "error"),
        checks,
      };
      return dto as T;
    }

    case "manage_setup_plugin": {
      const dryRun = Boolean(args?.dryRun ?? false);
      const steps = await tauriInvoke<RustSetupStepDto[]>("manage_setup_plugin", { dryRun });
      const installed = steps.length > 0 && steps.every((s) => s.done);
      const message =
        steps.map((s) => `${s.done ? "✓" : "○"} ${s.what}`).join(" · ") ||
        "Plugin setup finished.";
      return { installed, path: "", message } as T;
    }

    // -----------------------------------------------------------------------
    // Chat / OpenCode ACP Agent
    // -----------------------------------------------------------------------
    case "chat_agents_status": {
      const list = await tauriInvoke<RustAgentInfoDto[]>("chat_agents_status");
      return list.map(mapRustAgentInfo) as T;
    }

    case "chat_session_start": {
      const agent = asString(args?.agent) ?? null;
      const careerKey = asString(args?.careerKey);
      if (careerKey) activeChatCareer = careerKey;
      const res = await tauriInvoke<RustChatStateDto>("chat_session_start", { agent });
      return mapRustChatState(res) as T;
    }

    case "chat_send": {
      const text = String(args?.text ?? "");
      const ctx = (args?.context as ChatContextPayload) ?? {};
      let savePath = ctx.savePath ?? null;
      if (!savePath && ctx.snapshotId != null) {
        savePath = savePathBySnapshotId.get(ctx.snapshotId) ?? null;
      }
      const career =
        (ctx.snapshotId != null ? careerBySnapshotId.get(ctx.snapshotId) : null) ??
        (savePath ? careerBySavePath.get(savePath) : null) ??
        activeChatCareer ??
        null;

      const selectionParts: string[] = [];
      if (ctx.selectedPlayerUid != null) selectionParts.push(`player uid ${ctx.selectedPlayerUid}`);
      if (ctx.selectedClubUid != null) selectionParts.push(`club uid ${ctx.selectedClubUid}`);
      if (ctx.selectedStaffUid != null) selectionParts.push(`staff uid ${ctx.selectedStaffUid}`);
      if (ctx.attachedLabels && ctx.attachedLabels.length > 0) {
        selectionParts.push(...ctx.attachedLabels);
      }

      await tauriInvoke<void>("chat_send", {
        text,
        context: {
          savePath,
          career,
          managedClub: ctx.clubName ?? null,
          inGameDate: ctx.gameDate ?? null,
          view: ctx.activeView ?? null,
          selection: selectionParts.length > 0 ? selectionParts.join(", ") : null,
        },
      });
      return { accepted: true } as T;
    }

    case "chat_cancel": {
      await tauriInvoke<void>("chat_cancel");
      return { cancelled: true } as T;
    }

    case "chat_set_option": {
      await tauriInvoke<void>("chat_set_option", {
        optionId: String(args?.optionId ?? ""),
        valueId: String(args?.valueId ?? ""),
      });
      return { ok: true } as T;
    }

    case "chat_answer_permission": {
      await tauriInvoke<void>("chat_answer_permission", {
        requestId: String(args?.requestId ?? ""),
        optionId: String(args?.optionId ?? ""),
      });
      return { ok: true } as T;
    }

    case "chat_new_conversation": {
      const agent = asString(args?.agent) ?? activeChatAgent;
      const careerKey = asString(args?.careerKey);
      if (careerKey) activeChatCareer = careerKey;
      const resetState = await tauriInvoke<RustChatStateDto>("chat_new_conversation");
      try {
        const liveState = await tauriInvoke<RustChatStateDto>("chat_session_start", {
          agent,
        });
        return mapRustChatState(liveState) as T;
      } catch {
        return mapRustChatState(resetState) as T;
      }
    }

    case "chat_history_list": {
      const career = asString(args?.careerKey) ?? activeChatCareer ?? "";
      const list = await tauriInvoke<RustConversationSummaryDto[]>("chat_history_list", {
        career,
      });
      const mapped: ChatConversationSummaryDto[] = list.map((c) => ({
        id: String(c.id),
        title: c.title,
        agent: (c.agent || "opencode") as ChatAgentId,
        careerKey: c.career || null,
        updatedAt: parseTimestampMs(c.updatedAt),
        messageCount: Number(c.messageCount ?? 0),
      }));
      return mapped as T;
    }

    case "chat_conversation_open": {
      const id = Number(args?.conversationId);
      const res = await tauriInvoke<RustChatStateDto>("chat_conversation_open", { id });
      return mapRustChatState(res) as T;
    }

    case "chat_conversation_delete": {
      const id = Number(args?.conversationId);
      if (Number.isFinite(id)) {
        await tauriInvoke<void>("chat_conversation_delete", { id });
      }
      if (activeChatConversationId === String(args?.conversationId ?? "")) {
        activeChatConversationId = null;
      }
      return { deleted: true } as T;
    }

    default:
      return tauriInvoke<T>(cmd, args);
  }
}

// ---------------------------------------------------------------------------
// Event Stream Adapters (`chat:event` & `import:progress`)
// ---------------------------------------------------------------------------

export async function subscribeTauriChatEvent(
  handler: (event: ChatStreamEvent) => void
): Promise<UnlistenFn> {
  return tauriListen<RustChatEventEnvelope>("chat:event", (ev) => {
    const envelope = ev.payload;
    if (!envelope || typeof envelope.kind !== "string") return;
    const p = isRecord(envelope.payload) ? envelope.payload : {};

    switch (envelope.kind) {
      case "status": {
        const status = String(p.status ?? "");
        const agentId = asString(p.agentId);
        if (agentId) activeChatAgent = agentId as ChatAgentId;
        if (status === "no_login") {
          const hint = asString(p.loginHint);
          const methods: ChatAuthMethodDto[] = Array.isArray(p.authMethods)
            ? p.authMethods
                .filter(isRecord)
                .map((m) => ({
                  id: String(m.id ?? ""),
                  name: String(m.name ?? m.id ?? "Sign in"),
                  description: asString(m.description),
                }))
                .filter((m) => m.id.length > 0)
            : [];
          handler({
            type: "status",
            status: "no_login",
            loginHint: hint ?? null,
            authMethods: methods,
            error: hint ? `Authentication required: ${hint}` : "Agent login required.",
          });
        } else if (status === "failed") {
          handler({
            type: "status",
            status: "failed",
            error: asString(p.message) ?? asString(p.error) ?? "Chat agent failed to start.",
          });
        } else if (
          status === "starting" ||
          status === "ready" ||
          status === "answering" ||
          status === "off"
        ) {
          handler({
            type: "status",
            status,
            resumed: status === "ready" ? Boolean(p.resumed) : undefined,
          });
        }
        break;
      }

      case "config_options": {
        const rawOpts = Array.isArray(p.options)
          ? (p.options as RustChatConfigOptionDto[])
          : [];
        handler({
          type: "config_options",
          options: mapRustConfigOptions(rawOpts, activeChatAgent),
        });
        break;
      }

      case "entry_append": {
        const index = asNumber(p.index) ?? 0;
        const entry = mapRustChatEntry(p.entry, index);
        if (entry) {
          handler({ type: "entry_upsert", entry });
        }
        break;
      }

      case "entry_delta": {
        const index = asNumber(p.index) ?? 0;
        // Fast path: 20ms coalesced incremental text delta emitted by chat_bridge.rs
        if (
          typeof p.delta === "string" &&
          (p.kind === "thought" || p.kind === "answer")
        ) {
          handler({
            type: "text_delta",
            entryId: `entry-${index}`,
            kind: p.kind,
            delta: p.delta,
          });
          break;
        }
        // Full entry replacement (tool call updates, permission answers, foreign blocks)
        const entry = mapRustChatEntry(p.entry, index);
        if (entry) {
          handler({ type: "entry_upsert", entry });
        }
        break;
      }

      case "permission": {
        const index = asNumber(p.index) ?? 0;
        const requestId = asString(p.requestId) ?? undefined;
        const entry = mapRustChatEntry(p.entry, index, requestId);
        if (entry) {
          handler({ type: "entry_upsert", entry });
        }
        break;
      }

      case "commands": {
        const rawCmds = Array.isArray(p.commands) ? p.commands : [];
        const commands: ChatCommandDto[] = rawCmds
          .filter(isRecord)
          .map((c) => ({
            name: String(c.name ?? ""),
            description: String(c.description ?? ""),
            source: String(c.source ?? "agent"),
          }))
          .filter((c) => c.name.length > 0);
        handler({ type: "commands", commands });
        break;
      }

      case "usage": {
        const used = asNumber(p.used) ?? 0;
        const size = asNumber(p.size) ?? 200_000;
        handler({ type: "usage", usage: { used, size } });
        break;
      }

      case "error": {
        const msg = asString(p.message) ?? "Chat agent error.";
        handler({ type: "turn_end", reason: "error", error: msg });
        break;
      }

      case "turn_ended": {
        const rawReason = String(p.reason ?? "done").toLowerCase();
        const reason: Extract<ChatStreamEvent, { type: "turn_end" }>["reason"] =
          rawReason === "cancelled" ||
          rawReason === "refused" ||
          rawReason === "out_of_tokens" ||
          rawReason === "error"
            ? rawReason
            : "done";
        handler({ type: "turn_end", reason });
        break;
      }

      default:
        break;
    }
  });
}

export async function subscribeTauriImportProgress(
  handler: (event: ImportProgressEvent) => void
): Promise<UnlistenFn> {
  return tauriListen<RustImportProgressEvent>("import:progress", (ev) => {
    const p = ev.payload;
    if (!p) return;

    if (p.done && !p.error && p.snapshotId != null && p.savePath) {
      savePathBySnapshotId.set(p.snapshotId, p.savePath);
    }

    const totalTables = p.total > 0 ? p.total : 1;
    const completedTables = Math.max(0, p.completed ?? 0);

    let stage: ImportProgressEvent["stage"];
    if (p.error) {
      stage = "error";
    } else if (p.done) {
      stage = "done";
    } else if (completedTables === 0 && p.table === "opening save") {
      stage = "starting";
    } else if (completedTables >= totalTables) {
      stage = "indexing";
    } else {
      stage = "reading";
    }

    const percent = p.error
      ? 0
      : p.done
        ? 100
        : Math.min(99, Math.max(2, Math.round((completedTables / totalTables) * 100)));

    handler({
      savePath: p.savePath,
      stage,
      tableName: p.table || undefined,
      completedTables,
      totalTables,
      percent,
      snapshotId: p.snapshotId ?? undefined,
      message: p.error ?? (p.table || undefined),
    });
  });
}

export async function subscribeTauriSavesChanged(
  handler: (event: SavesChangedEvent) => void
): Promise<UnlistenFn> {
  return tauriListen<SavesChangedEvent>("saves:changed", (ev) => {
    if (ev.payload && ev.payload.path) {
      handler(ev.payload);
    }
  });
}
