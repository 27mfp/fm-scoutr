import type {
  AppBootstrapDto,
  CareerGroupDto,
  CatalogTableSummaryDto,
  ChatAgentId,
  ChatAgentStatusDto,
  ChatConfigOptionDto,
  ChatConversationSummaryDto,
  ChatEntryDto,
  ChatSessionDto,
  ChatStreamEvent,
  ClubProfileDto,
  ClubRowDto,
  CompareSnapshotsDto,
  DashboardDto,
  FixturesDto,
  ImportProgressEvent,
  ManageDoctorDto,
  ManageLiveProbeDto,
  ManageToolDto,
  NewGensDto,
  PlayerHistoryDto,
  PlayerProfileDto,
  PlayerProgressionDto,
  PlayerRowDto,
  PreferencesDto,
  SaveBackupDto,
  SaveItemDto,
  SavedFilterDto,
  SquadBestXiDto,
  SquadBulkPresetDto,
  SquadDto,
  StaffProfileDto,
  StaffRowDto,
  TableReadResultDto,
} from "@/lib/ipc";

type Listener<T> = (payload: T) => void;
const listeners: Record<string, Set<Listener<unknown>>> = {
  "chat:event": new Set(),
  "import:progress": new Set(),
};

export function subscribeMockEvent<T>(channel: string, handler: Listener<T>): () => void {
  if (!listeners[channel]) listeners[channel] = new Set();
  const fn = handler as Listener<unknown>;
  listeners[channel].add(fn);
  return () => {
    listeners[channel]?.delete(fn);
  };
}

function emitMock<T>(channel: string, payload: T) {
  const set = listeners[channel];
  if (!set) return;
  for (const fn of set) {
    fn(payload);
  }
}

const now = Date.now();

let mockPrefs: PreferencesDto = {
  dateStyle: "european",
  timeStyle: "twenty_four",
  zone: "local",
  seconds: false,
  importTime: "relative",
  autoImport: false,
  currencyCode: "€",
  moneyScale: 1.0,
  wagePeriod: "weekly",
  theme: "dark",
  uiScale: 1.0,
  bridgeAddr: "",
  fogOfWar: false,
  language: "en",
  autoPollLive: true,
  playerColumns: ["nationality", "value", "wage", "best_role"],
  graphicsFolders: [],
  chat: {
    agent: "opencode",
    customCommand: "",
    open: true,
    width: 420,
    proposals: true,
    claudeLogin: "subscription",
    piLocal: false,
    choices: {
      opencode: {
        model: "CLIProxyAPI/claude-sonnet-4-6",
        effort: "medium",
        speed: "standard",
      },
    },
  },
};

const mockSaves: SaveItemDto[] = [
  {
    id: "save-lusitano-nov",
    path: "/saves/Atletico_Lusitano_S3_Nov.fm",
    fileName: "Atletico_Lusitano_S3_Nov.fm",
    careerKey: "atletico-lusitano",
    careerName: "Atlético Lusitano",
    managerName: "Alex Tavares",
    clubName: "Atlético Lusitano",
    clubUid: 1001,
    clubUniqueId: 100100,
    gameDate: "2028-11-18",
    modifiedAt: now - 1000 * 60 * 14,
    sizeBytes: 148_400_000,
    snapshotId: 101,
    importedAt: now - 1000 * 60 * 42,
    isStale: true,
    isLastPlayed: true,
    gameVersion: "FM27",
  },
  {
    id: "save-lusitano-aug",
    path: "/saves/Atletico_Lusitano_S3_Aug.fm",
    fileName: "Atletico_Lusitano_S3_Aug.fm",
    careerKey: "atletico-lusitano",
    careerName: "Atlético Lusitano",
    managerName: "Alex Tavares",
    clubName: "Atlético Lusitano",
    clubUid: 1001,
    clubUniqueId: 100100,
    gameDate: "2028-08-29",
    modifiedAt: now - 1000 * 60 * 60 * 28,
    sizeBytes: 145_200_000,
    snapshotId: 98,
    importedAt: now - 1000 * 60 * 60 * 27,
    isStale: false,
    isLastPlayed: false,
    gameVersion: "FM27",
  },
  {
    id: "save-valverde-s1",
    path: "/saves/Valverde_SC_YouthOnly.fm",
    fileName: "Valverde_SC_YouthOnly.fm",
    careerKey: "valverde-sc",
    careerName: "Valverde SC",
    managerName: "Alex Tavares",
    clubName: "Valverde SC",
    clubUid: 1004,
    clubUniqueId: 100400,
    gameDate: "2027-02-11",
    modifiedAt: now - 1000 * 60 * 60 * 96,
    sizeBytes: 112_900_000,
    snapshotId: 84,
    importedAt: now - 1000 * 60 * 60 * 95,
    isStale: false,
    isLastPlayed: false,
    gameVersion: "FM27",
  },
];

function buildCareers(): CareerGroupDto[] {
  const map = new Map<string, CareerGroupDto>();
  for (const s of mockSaves) {
    const existing = map.get(s.careerKey);
    if (existing) {
      existing.saves.push(s);
    } else {
      map.set(s.careerKey, {
        careerKey: s.careerKey,
        careerName: s.careerName,
        clubName: s.clubName,
        clubUniqueId: s.clubUniqueId,
        latestGameDate: s.gameDate,
        isLastPlayed: s.isLastPlayed,
        saves: [s],
      });
    }
  }
  return Array.from(map.values());
}

const mockPlayers: PlayerRowDto[] = [
  {
    uid: 5001,
    ordinal: 0,
    uniqueId: 2005001,
    name: "Diogo Mendes",
    clubUid: 1001,
    clubUniqueId: 100100,
    clubName: "Atlético Lusitano",
    position: "DM, M (C)",
    nationality: "Portugal",
    age: 22,
    ca: 152,
    pa: 171,
    value: 34_500_000,
    estValue: 38_000_000,
    wage: 42_000,
    contractEnd: "2031-06-30",
    bestRole: "DLP (Su)",
    bestRoleScore: 84,
    isMyClub: true,
    isShortlisted: false,
  },
  {
    uid: 5002,
    ordinal: 1,
    uniqueId: 2005002,
    name: "Mateo Valdés",
    clubUid: 1002,
    clubUniqueId: 100200,
    clubName: "Real Valência Norte",
    position: "AM (RL), ST",
    nationality: "Argentina",
    age: 19,
    ca: 138,
    pa: 179,
    value: 18_500_000,
    estValue: 22_000_000,
    wage: 16_500,
    contractEnd: "2029-06-30",
    bestRole: "IF (At)",
    bestRoleScore: 81,
    isMyClub: false,
    isShortlisted: true,
  },
  {
    uid: 5003,
    ordinal: 2,
    uniqueId: 2005003,
    name: "Tiago Ferreira",
    clubUid: 1001,
    clubUniqueId: 100100,
    clubName: "Atlético Lusitano",
    position: "D (C)",
    nationality: "Portugal",
    age: 25,
    ca: 156,
    pa: 160,
    value: 29_000_000,
    estValue: 31_000_000,
    wage: 58_000,
    contractEnd: "2029-06-30",
    bestRole: "BPD (De)",
    bestRoleScore: 86,
    isMyClub: true,
    isShortlisted: false,
  },
  {
    uid: 5004,
    ordinal: 3,
    uniqueId: 2005004,
    name: "Lucas Andrade",
    clubUid: 1001,
    clubUniqueId: 100100,
    clubName: "Atlético Lusitano",
    position: "ST (C)",
    nationality: "Brazil",
    age: 23,
    ca: 159,
    pa: 168,
    value: 46_000_000,
    estValue: 52_000_000,
    wage: 74_000,
    contractEnd: "2032-06-30",
    bestRole: "AF (At)",
    bestRoleScore: 88,
    isMyClub: true,
    isShortlisted: false,
  },
  {
    uid: 5005,
    ordinal: 4,
    uniqueId: 2005005,
    name: "Soren Lindqvist",
    clubUid: 1003,
    clubUniqueId: 100300,
    clubName: "Nordic FC",
    position: "D (L), WB (L)",
    nationality: "Denmark",
    age: 20,
    ca: 136,
    pa: 169,
    value: 11_200_000,
    estValue: 13_500_000,
    wage: 14_000,
    contractEnd: "2029-06-30",
    bestRole: "WB (At)",
    bestRoleScore: 79,
    isMyClub: false,
    isShortlisted: true,
  },
  {
    uid: 5006,
    ordinal: 5,
    uniqueId: 2005006,
    name: "Rafael Costa",
    clubUid: 1001,
    clubUniqueId: 100100,
    clubName: "Atlético Lusitano",
    position: "GK",
    nationality: "Portugal",
    age: 26,
    ca: 154,
    pa: 158,
    value: 24_000_000,
    estValue: 26_000_000,
    wage: 52_000,
    contractEnd: "2031-06-30",
    bestRole: "SK (Su)",
    bestRoleScore: 85,
    isMyClub: true,
    isShortlisted: false,
  },
  {
    uid: 5007,
    ordinal: 6,
    uniqueId: 2005007,
    name: "Koji Takahashi",
    clubUid: 1005,
    clubUniqueId: 100500,
    clubName: "Sporting Ribatejo",
    position: "M (C), AM (C)",
    nationality: "Japan",
    age: 21,
    ca: 141,
    pa: 167,
    value: 15_800_000,
    estValue: 18_200_000,
    wage: 19_000,
    contractEnd: "2030-06-30",
    bestRole: "MEZ (At)",
    bestRoleScore: 82,
    isMyClub: false,
    isShortlisted: true,
  },
  {
    uid: 5008,
    ordinal: 7,
    uniqueId: 2005008,
    name: "João Batista",
    clubUid: 1001,
    clubUniqueId: 100100,
    clubName: "Atlético Lusitano",
    position: "D (R), WB (R)",
    nationality: "Portugal",
    age: 18,
    ca: 124,
    pa: 174,
    value: 9_400_000,
    estValue: 12_000_000,
    wage: 6_500,
    contractEnd: "2031-06-30",
    bestRole: "IWB (Su)",
    bestRoleScore: 76,
    isMyClub: true,
    isShortlisted: false,
  },
];

const mockClubs: ClubRowDto[] = [
  {
    uid: 1001,
    uniqueId: 100100,
    name: "Atlético Lusitano",
    shortName: "Lusitano",
    nation: "Portugal",
    reputation: 7850,
    balance: 48_200_000,
    transferBudget: 28_500_000,
    wageBudget: 950_000,
    stadiumName: "Estádio da Serra",
    stadiumCapacity: 46500,
  },
  {
    uid: 1002,
    uniqueId: 100200,
    name: "Real Valência Norte",
    shortName: "Valência Norte",
    nation: "Spain",
    reputation: 7620,
    balance: 31_400_000,
    transferBudget: 19_000_000,
    wageBudget: 880_000,
    stadiumName: "Estadio del Turia",
    stadiumCapacity: 41000,
  },
  {
    uid: 1003,
    uniqueId: 100300,
    name: "Nordic FC",
    shortName: "Nordic",
    nation: "Denmark",
    reputation: 6940,
    balance: 18_700_000,
    transferBudget: 9_400_000,
    wageBudget: 340_000,
    stadiumName: "Nordic Park",
    stadiumCapacity: 28200,
  },
  {
    uid: 1005,
    uniqueId: 100500,
    name: "Sporting Ribatejo",
    shortName: "Ribatejo",
    nation: "Portugal",
    reputation: 7100,
    balance: 14_200_000,
    transferBudget: 8_100_000,
    wageBudget: 410_000,
    stadiumName: "Campo do Tejo",
    stadiumCapacity: 24800,
  },
];

const mockStaff: StaffRowDto[] = [
  {
    uid: 9001,
    ordinal: 0,
    uniqueId: 29001,
    name: "Nuno Monteiro",
    clubUid: 1001,
    clubName: "Atlético Lusitano",
    job: "Assistant Manager",
    nationality: "Portugal",
    age: 44,
    ca: 158,
    pa: 165,
    wage: 18_500,
    contractEnd: "2030-06-30",
  },
  {
    uid: 9002,
    ordinal: 1,
    uniqueId: 29002,
    name: "Elena Varga",
    clubUid: 1001,
    clubName: "Atlético Lusitano",
    job: "Chief Scout",
    nationality: "Croatia",
    age: 39,
    ca: 162,
    pa: 170,
    wage: 14_200,
    contractEnd: "2031-06-30",
  },
];

const mockLiveProbe: ManageLiveProbeDto = {
  connected: true,
  bridgeAddr: "local-bridge",
  gameVersion: "FM27 27.2.0",
  inGameDate: "2028-11-18",
  clubName: "Atlético Lusitano",
  inLiveMatch: false,
  screenName: "Club Home · Inbox",
  blockers: [
    {
      id: "blk-1",
      kind: "inbox_must_respond",
      title: "Team Selection Required",
      detail: "Matchday squad vs Sporting Ribatejo needs confirmation before continuing.",
    },
  ],
  probedAt: now,
};

const mockManageTools: ManageToolDto[] = [
  {
    name: "tactics_set_mentality",
    title: "Set Tactical Mentality",
    category: "Tactics",
    description: "Adjust active tactic mentality in the live FM27 session.",
    mutating: true,
    requiresLive: true,
    params: [
      {
        name: "mentality",
        type: "enum",
        required: true,
        description: "Target tactical mentality",
        enumValues: ["Cautious", "Balanced", "Positive", "Attacking"],
      },
      {
        name: "slot",
        type: "number",
        required: false,
        description: "Tactic slot (1–3)",
        defaultValue: 1,
      },
    ],
  },
  {
    name: "shortlist_add_player",
    title: "Add Player to Shortlist",
    category: "Scouting",
    description: "Add a scouted target to your live shortlist.",
    mutating: true,
    requiresLive: true,
    params: [
      { name: "player_uid", type: "number", required: true, description: "Player UID" },
      { name: "duration_months", type: "number", required: false, description: "Keep duration", defaultValue: 12 },
    ],
  },
  {
    name: "training_assign_focus",
    title: "Assign Individual Training Focus",
    category: "Training",
    description: "Set an individual role or attribute focus for a squad player.",
    mutating: true,
    requiresLive: true,
    params: [
      { name: "player_uid", type: "number", required: true, description: "Player UID" },
      { name: "focus", type: "string", required: true, description: "Training focus name" },
    ],
  },
  {
    name: "game_continue",
    title: "Advance Calendar",
    category: "Live Flow",
    description: "Trigger Continue in the live game bridge when no blockers remain.",
    mutating: true,
    requiresLive: true,
    params: [],
  },
];

const mockAgents: ChatAgentStatusDto[] = [
  {
    id: "opencode",
    name: "OpenCode",
    command: "opencode acp",
    available: true,
    version: "1.3.2",
    note: "Recommended multi-provider ACP agent",
  },
  {
    id: "claude",
    name: "Claude Code",
    command: "claude-agent-acp",
    available: true,
    version: "2.1.4",
    note: "Anthropic Claude ACP adapter",
  },
  {
    id: "codex",
    name: "Codex",
    command: "codex-acp",
    available: true,
    version: "0.9.1",
    note: "OpenAI Codex ACP adapter",
  },
  {
    id: "gemini",
    name: "Gemini",
    command: "agy acp",
    available: true,
    version: "0.6.0",
    note: "Google Antigravity ACP CLI",
  },
  {
    id: "pi",
    name: "Pi",
    command: "pi-acp",
    available: false,
    version: null,
    note: "Not detected on PATH",
  },
  {
    id: "custom",
    name: "Custom ACP",
    command: "",
    available: true,
    version: null,
    note: "User-configured ACP command (no startup fence)",
  },
];

const mockConfigOptions: ChatConfigOptionDto[] = [
  {
    id: "model",
    category: "model",
    label: "Model",
    currentValue: "CLIProxyAPI/claude-sonnet-4-6",
    options: [
      {
        id: "CLIProxyAPI/claude-sonnet-4-6",
        label: "Claude Sonnet 4.6",
        provider: "CLIProxyAPI",
        description: "Fast tactical & scouting analysis",
        contextWindow: 200000,
        reasoning: true,
      },
      {
        id: "CLIProxyAPI/claude-opus-4-6",
        label: "Claude Opus 4.6",
        provider: "CLIProxyAPI",
        description: "Deep squad & contract planning",
        contextWindow: 200000,
        reasoning: true,
      },
      {
        id: "CLIProxyAPI/gemini-2.5-pro",
        label: "Gemini 2.5 Pro",
        provider: "CLIProxyAPI",
        description: "Long-context save comparisons",
        contextWindow: 1000000,
        reasoning: true,
      },
      {
        id: "Nexus Fireworks/deepseek-r1-0528",
        label: "DeepSeek R1 0528",
        provider: "Nexus Fireworks",
        description: "High-throughput reasoning",
        contextWindow: 164000,
        reasoning: true,
      },
      {
        id: "Nexus Fireworks/qwen3-235b-a22b",
        label: "Qwen3 235B A22B",
        provider: "Nexus Fireworks",
        description: "Balanced analytical MoE",
        contextWindow: 131072,
      },
      {
        id: "OpenCode/gpt-5.2-codex",
        label: "GPT-5.2 Codex",
        provider: "OpenCode",
        description: "Structured tool orchestration",
        contextWindow: 256000,
        reasoning: true,
      },
      {
        id: "OpenCode/big-pickle",
        label: "Big Pickle",
        provider: "OpenCode",
        description: "Ultra-low-latency free tier",
        contextWindow: 128000,
      },
    ],
  },
  {
    id: "effort",
    category: "effort",
    label: "Effort",
    currentValue: "medium",
    options: [
      { id: "low", label: "Low" },
      { id: "medium", label: "Medium" },
      { id: "high", label: "High" },
    ],
  },
  {
    id: "speed",
    category: "speed",
    label: "Speed",
    currentValue: "standard",
    options: [
      { id: "standard", label: "Standard" },
      { id: "fast", label: "Fast" },
    ],
  },
];

const mockConversations: Map<string, ChatSessionDto> = new Map([
  [
    "conv-initial",
    {
      conversationId: "conv-initial",
      title: "Left-back succession & winter targets",
      agent: "opencode",
      sessionId: "acp-mock-001",
      readOnly: true,
      proposalsEnabled: true,
      fogOfWar: false,
      configOptions: structuredClone(mockConfigOptions),
      availableCommands: ["compact", "context", "usage", "cost"],
      entries: [],
      usage: { used: 18_400, size: 200_000 },
    },
  ],
  [
    "conv-prev-1",
    {
      conversationId: "conv-prev-1",
      title: "4-3-3 Gegenpress vs Sporting Ribatejo",
      agent: "opencode",
      sessionId: "acp-mock-000",
      readOnly: true,
      proposalsEnabled: true,
      fogOfWar: false,
      configOptions: structuredClone(mockConfigOptions),
      availableCommands: ["compact", "context", "usage"],
      entries: [
        {
          id: "e-old-1",
          kind: "question",
          text: "How should we set up against Sporting Ribatejo away?",
          createdAt: now - 1000 * 60 * 90,
        },
        {
          id: "e-old-2",
          kind: "tools",
          calls: [
            {
              id: "tc-old-1",
              tool: "squad_overview",
              title: "Squad overview",
              detail: "club=Atlético Lusitano",
              state: "done",
            },
            {
              id: "tc-old-2",
              tool: "club_fixtures",
              title: "Upcoming fixtures",
              detail: "limit=5",
              state: "done",
            },
          ],
        },
        {
          id: "e-old-3",
          kind: "answer",
          text: "Sporting Ribatejo leave space behind their right wing-back. Start **[Diogo Mendes](player:5001)** as DLP (Su) to recycle possession and attack their left half-space with **[Lucas Andrade](player:5004)** running channels.",
        },
      ],
      usage: { used: 24_200, size: 200_000 },
    },
  ],
]);

let activeCancelToken = 0;

function simulateOpenCodeReply(conversationId: string, promptText: string) {
  const token = ++activeCancelToken;
  const conv = mockConversations.get(conversationId);
  if (!conv) return;

  const qEntry: ChatEntryDto = {
    id: `q-${Date.now()}`,
    kind: "question",
    text: promptText,
    createdAt: Date.now(),
  };
  conv.entries.push(qEntry);
  if (conv.entries.length === 1) {
    conv.title = promptText.slice(0, 48);
  }
  emitMock<ChatStreamEvent>("chat:event", { type: "entry_upsert", entry: qEntry });

  const thoughtId = `th-${Date.now()}`;
  const toolsId = `tl-${Date.now()}`;
  const answerId = `an-${Date.now()}`;

  window.setTimeout(() => {
    if (token !== activeCancelToken) return;
    const thought: ChatEntryDto = {
      id: thoughtId,
      kind: "thought",
      text: "Checking Atlético Lusitano's current squad depth, contract expiry dates, and shortlisted U-21 profiles from the active snapshot...",
      streaming: true,
    };
    conv.entries.push(thought);
    emitMock<ChatStreamEvent>("chat:event", { type: "entry_upsert", entry: thought });
  }, 180);

  window.setTimeout(() => {
    if (token !== activeCancelToken) return;
    const tools: ChatEntryDto = {
      id: toolsId,
      kind: "tools",
      calls: [
        {
          id: "c1",
          tool: "players_search",
          title: "Search players",
          detail: "max_age=21, min_pa=165, limit=5",
          state: "running",
        },
      ],
    };
    conv.entries.push(tools);
    emitMock<ChatStreamEvent>("chat:event", { type: "entry_upsert", entry: tools });
  }, 420);

  window.setTimeout(() => {
    if (token !== activeCancelToken) return;
    emitMock<ChatStreamEvent>("chat:event", {
      type: "entry_upsert",
      entry: {
        id: thoughtId,
        kind: "thought",
        text: "Checking Atlético Lusitano's current squad depth, contract expiry dates, and shortlisted U-21 profiles from the active snapshot. Found two high-headroom targets fitting the €28.5M budget.",
        streaming: false,
      },
    });
    const doneTools: ChatEntryDto = {
      id: toolsId,
      kind: "tools",
      calls: [
        {
          id: "c1",
          tool: "players_search",
          title: "Search players",
          detail: "max_age=21, min_pa=165, limit=5",
          state: "done",
        },
        {
          id: "c2",
          tool: "club_finances",
          title: "Read club finances",
          detail: "club=Atlético Lusitano",
          state: "done",
        },
      ],
    };
    const idx = conv.entries.findIndex((e) => e.id === toolsId);
    if (idx >= 0) conv.entries[idx] = doneTools;
    emitMock<ChatStreamEvent>("chat:event", { type: "entry_upsert", entry: doneTools });
  }, 900);

  const answerChunks = [
    "Based on the **Atlético Lusitano** snapshot (`2028-11-18`), here are the top actionable takeaways:\n\n",
    "1. **Priority Target — [Mateo Valdés](player:5002)** (`Real Valência Norte`, age 19, CA 138 / PA 179): Contract expires in June 2029, making a winter move around **€18.5M** well inside your €28.5M transfer budget.\n",
    "2. **Left-Back Cover — [Soren Lindqvist](player:5005)** (`Nordic FC`, age 20, CA 136 / PA 169): Ideal attacking Wing-Back (`WB (At)` 79%) at €14k/wk.\n",
    "3. **Internal Core**: Keep **[Diogo Mendes](player:5001)** anchoring midfield and rotate **[João Batista](player:5008)** into cup fixtures to accelerate his development.\n\n",
    "| Player | Pos | Age | CA / PA | Est. Value |\n| --- | --- | ---: | ---: | ---: |\n| Mateo Valdés | AM (RL), ST | 19 | 138 / 179 | €18.5M |\n| Soren Lindqvist | D/WB (L) | 20 | 136 / 169 | €11.2M |\n| Koji Takahashi | M/AM (C) | 21 | 141 / 167 | €15.8M |",
  ];

  let acc = "";
  answerChunks.forEach((chunk, i) => {
    window.setTimeout(() => {
      if (token !== activeCancelToken) return;
      acc += chunk;
      const entry: ChatEntryDto = {
        id: answerId,
        kind: "answer",
        text: acc,
        streaming: i < answerChunks.length - 1,
      };
      const existing = conv.entries.findIndex((e) => e.id === answerId);
      if (existing >= 0) conv.entries[existing] = entry;
      else conv.entries.push(entry);
      emitMock<ChatStreamEvent>("chat:event", { type: "entry_upsert", entry });
    }, 1150 + i * 220);
  });

  window.setTimeout(() => {
    if (token !== activeCancelToken) return;
    const proposalEntry: ChatEntryDto = {
      id: `prop-${Date.now()}`,
      kind: "proposal",
      callId: "propose-1",
      proposal: {
        tool: "shortlist_add_player",
        summary: "Add Mateo Valdés (UID 5002) to your 12-month live shortlist ahead of the January window.",
        arguments: {
          player_uid: 5002,
          duration_months: 12,
        },
      },
    };
    conv.entries.push(proposalEntry);
    emitMock<ChatStreamEvent>("chat:event", { type: "entry_upsert", entry: proposalEntry });

    conv.usage = { used: Math.min(conv.usage.size, conv.usage.used + 4_650), size: conv.usage.size };
    emitMock<ChatStreamEvent>("chat:event", { type: "usage", usage: conv.usage });
    emitMock<ChatStreamEvent>("chat:event", { type: "turn_end", reason: "done" });
  }, 1150 + answerChunks.length * 220 + 180);
}

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  switch (cmd) {
    case "app_bootstrap": {
      const dto: AppBootstrapDto = {
        appVersion: "0.9.0-dev",
        catalogPath: "~/.local/share/fm-scoutr/catalog.sqlite3",
        snapshotCount: 3,
        preferences: mockPrefs,
        saves: mockSaves,
        careers: buildCareers(),
        activeSavePath: mockSaves[0].path,
        activeSnapshotId: mockSaves[0].snapshotId,
        liveStatus: mockLiveProbe,
        chatAgents: mockAgents,
      };
      return dto as T;
    }

    case "saves_scan":
    case "saves_choose_folder":
      return { folder: "/saves", saves: mockSaves, careers: buildCareers() } as T;

    case "save_import_start": {
      const savePath = String(args?.savePath ?? mockSaves[0].path);
      const tables = ["players", "clubs", "staff", "contracts", "fixtures", "finances"];
      tables.forEach((tableName, idx) => {
        window.setTimeout(() => {
          emitMock<ImportProgressEvent>("import:progress", {
            savePath,
            stage: idx === tables.length - 1 ? "done" : "indexing",
            tableName,
            completedTables: idx + 1,
            totalTables: tables.length,
            percent: Math.round(((idx + 1) / tables.length) * 100),
            snapshotId: 102,
          });
          if (idx === tables.length - 1) {
            const target = mockSaves.find((s) => s.path === savePath);
            if (target) {
              target.isStale = false;
              target.snapshotId = 102;
              target.importedAt = Date.now();
            }
          }
        }, 160 * (idx + 1));
      });
      return { started: true, snapshotId: 102 } as T;
    }

    case "save_remove_to_trash":
      return { removed: true } as T;

    case "save_backups_list": {
      const list: SaveBackupDto[] = [
        {
          id: "bk-1",
          path: "/backups/Atletico_Lusitano_S3_Nov_pre_edit.fm",
          fileName: "Atletico_Lusitano_S3_Nov_pre_edit.fm",
          createdAt: now - 1000 * 60 * 60 * 6,
          sizeBytes: 148_100_000,
          label: "Pre-January Window",
        },
      ];
      return list as T;
    }

    case "save_backup_create":
      return {
        id: `bk-${Date.now()}`,
        path: "/backups/manual_backup.fm",
        fileName: "manual_backup.fm",
        createdAt: Date.now(),
        sizeBytes: 148_400_000,
        label: String(args?.label ?? "Manual backup"),
      } as T;

    case "save_backup_restore":
      return { restored: true } as T;

    case "save_edit_journals_list":
      return [] as T;

    case "save_edit_journal_undo":
      return { outputPath: String(args?.journalPath ?? ""), restoredFields: 0 } as T;

    case "catalog_prune":
      return { removedSnapshots: 1, reclaimedBytes: 24_500_000 } as T;

    case "dashboard_read": {
      const dto: DashboardDto = {
        clubName: "Atlético Lusitano",
        clubUid: 1001,
        clubUniqueId: 100100,
        managerName: "Alex Tavares",
        gameDate: "2028-11-18",
        leaguePosition: 2,
        leagueName: "Primeira Divisão",
        points: 28,
        played: 11,
        goalDifference: 19,
        form: ["W", "W", "D", "W", "W"],
        transferBudget: 28_500_000,
        wageBudget: 950_000,
        wageSpend: 812_000,
        balance: 48_200_000,
        squadCount: 25,
        averageAge: 23.4,
        averageCa: 149,
        nextMatch: {
          date: "2028-11-21",
          competition: "Primeira Divisão",
          competitionDbId: 7001,
          opponentName: "Sporting Ribatejo",
          opponentClubUid: 1005,
          opponentClubUniqueId: 100500,
          venue: "away",
          daysUntil: 3,
        },
        expiringContracts: [
          {
            playerUid: 5003,
            uniqueId: 2005003,
            name: "Tiago Ferreira",
            position: "D (C)",
            age: 25,
            expiresOn: "2029-06-30",
            wage: 58_000,
          },
        ],
        injuries: [
          {
            playerUid: 5008,
            uniqueId: 2005008,
            name: "João Batista",
            position: "D (R)",
            injury: "Tight Hamstring",
            returnEstimate: "4 days",
          },
        ],
        shortlistCount: 3,
        unreadInboxCount: 4,
      };
      return dto as T;
    }

    case "players_query": {
      const p = (args?.params ?? {}) as Record<string, unknown>;
      const q = String(p.search ?? "").toLowerCase();
      const filtered = mockPlayers.filter((row) => {
        if (q && !row.name.toLowerCase().includes(q) && !row.clubName.toLowerCase().includes(q)) {
          return false;
        }
        if (p.shortlistedOnly && !row.isShortlisted) return false;
        if (p.myClubOnly && !row.isMyClub) return false;
        return true;
      });
      return { total: filtered.length, rows: filtered, managedClubUid: 1001 } as T;
    }

    case "player_profile_get": {
      const uid = Number(args?.uid ?? 5001);
      const base = mockPlayers.find((p) => p.uid === uid) ?? mockPlayers[0];
      const profile: PlayerProfileDto = {
        uid: base.uid,
        uniqueId: base.uniqueId,
        name: base.name,
        fullName: base.name,
        clubUid: base.clubUid,
        clubUniqueId: base.clubUniqueId,
        clubName: base.clubName,
        nationality: base.nationality,
        secondNationality: null,
        age: base.age,
        birthDate: "2006-04-12",
        heightCm: 181,
        weightKg: 75,
        positions: base.position.split(",").map((s) => s.trim()),
        preferredFoot: "Right",
        leftFoot: 11,
        rightFoot: 20,
        ca: base.ca,
        pa: base.pa,
        reputation: 6900,
        personality: "Model Citizen",
        value: base.value,
        wage: base.wage,
        contractStart: "2026-07-01",
        contractEnd: base.contractEnd,
        releaseClause: 65_000_000,
        isShortlisted: base.isShortlisted,
        isMyClub: base.isMyClub,
        note: "Key tactical anchor in 4-3-3.",
        roles: [
          { role: base.bestRole ?? "DLP", duty: "Support", score: base.bestRoleScore ?? 84, position: "DM" },
          { role: "Mezzala", duty: "Attack", score: 78, position: "MC" },
        ],
        attributes: {
          technical: {
            Passing: 17,
            "First Touch": 16,
            Technique: 16,
            Tackling: 15,
            Dribbling: 14,
            Finishing: 11,
            Marking: 14,
          },
          mental: {
            Decisions: 17,
            Vision: 18,
            Composure: 16,
            Anticipation: 16,
            "Work Rate": 15,
            Positioning: 15,
            Determination: 18,
          },
          physical: {
            Stamina: 16,
            Pace: 14,
            Acceleration: 15,
            Agility: 15,
            Balance: 16,
            Strength: 13,
            "Natural Fitness": 17,
          },
          goalkeeping: {},
          setPieces: { Corners: 14, "Free Kicks": 13, Penalties: 12 },
        },
        traits: ["Dictates Tempo", "Tries Killer Balls Often"],
        allFields: { uid: base.uid, ca: base.ca, pa: base.pa, club: base.clubName },
      };
      return profile as T;
    }

    case "player_history_get": {
      const dto: PlayerHistoryDto = {
        available: true,
        rows: [
          {
            season: "2027/28",
            clubName: "Atlético Lusitano",
            competitionType: "league",
            appearances: 31,
            subAppearances: 2,
            goals: 5,
            assists: 11,
            avgRating: 7.42,
          },
          {
            season: "2026/27",
            clubName: "Atlético Lusitano",
            competitionType: "league",
            appearances: 27,
            subAppearances: 5,
            goals: 3,
            assists: 8,
            avgRating: 7.18,
          },
        ],
      };
      return dto as T;
    }

    case "player_progression_get": {
      const dto: PlayerProgressionDto = {
        points: [
          { snapshotId: 98, gameDate: "2028-08-29", ca: 149, pa: 171, value: 30_000_000, keyAttributes: { Passing: 16, Vision: 17 } },
          { snapshotId: 101, gameDate: "2028-11-18", ca: 152, pa: 171, value: 34_500_000, keyAttributes: { Passing: 17, Vision: 18 } },
        ],
      };
      return dto as T;
    }

    case "player_note_save":
    case "club_note_save":
      return { saved: true } as T;

    case "player_shortlist_toggle": {
      const uid = Number(args?.uid);
      const row = mockPlayers.find((p) => p.uid === uid);
      if (row) row.isShortlisted = !row.isShortlisted;
      return { shortlisted: Boolean(row?.isShortlisted) } as T;
    }

    case "player_edit_apply":
      return { applied: true, backupPath: "/backups/auto_pre_edit.fm" } as T;

    case "players_export_csv":
      return { path: "~/.local/share/fm-scoutr/exports/players.csv", rowCount: mockPlayers.length } as T;

    case "saved_filters_list": {
      const list: SavedFilterDto[] = [
        {
          id: "flt-wonderkids",
          name: "U-21 Wonderkids (PA 165+)",
          kind: "players",
          params: { maxAge: 21, minPa: 165 },
          createdAt: now - 1000 * 60 * 60 * 24,
        },
      ];
      return list as T;
    }

    case "saved_filter_save":
      return {
        id: `flt-${Date.now()}`,
        ...(args?.filter as Record<string, unknown>),
        createdAt: Date.now(),
      } as T;

    case "saved_filter_delete":
      return { deleted: true } as T;

    case "clubs_query":
      return { total: mockClubs.length, rows: mockClubs } as T;

    case "club_profile_get": {
      const uid = Number(args?.uid ?? 1001);
      const club = mockClubs.find((c) => c.uid === uid) ?? mockClubs[0];
      const dto: ClubProfileDto = {
        uid: club.uid,
        uniqueId: club.uniqueId,
        name: club.name,
        shortName: club.shortName,
        nation: club.nation,
        reputation: club.reputation,
        finances: {
          balance: club.balance,
          transferBudget: club.transferBudget,
          wageBudget: club.wageBudget,
          monthlyIncome: 6_200_000,
          monthlyExpense: 4_850_000,
        },
        facilities: {
          training: 18,
          youth: 17,
          juniorCoaching: 18,
          youthRecruitment: 19,
          corporate: 16,
        },
        stadiums: [{ name: club.stadiumName ?? "Main Ground", capacity: club.stadiumCapacity, owned: true }],
        sponsorships: [{ name: "Lusitania Energy", annualValue: 12_400_000, expiresOn: "2030-06-30" }],
        affiliates: [{ clubName: "Valverde SC", relationship: "Loan Affiliate" }],
        staff: mockStaff.map((s) => ({ uid: s.uid, name: s.name, job: s.job, ca: s.ca })),
        note: "Strong academy pipeline; monitor wage ceiling.",
      };
      return dto as T;
    }

    case "staff_query":
      return { total: mockStaff.length, rows: mockStaff } as T;

    case "staff_profile_get": {
      const s = mockStaff[0];
      const dto: StaffProfileDto = {
        uid: s.uid,
        uniqueId: s.uniqueId,
        name: s.name,
        clubName: s.clubName,
        job: s.job,
        nationality: s.nationality,
        age: s.age,
        ca: s.ca,
        pa: s.pa,
        contract: { wage: s.wage, contractEnd: s.contractEnd, role: s.job },
        sections: {
          Coaching: { Tactical: 17, Attacking: 15, Defending: 16 },
          Mental: { "Man Management": 18, "Judging Ability": 16 },
        },
      };
      return dto as T;
    }

    case "squad_read": {
      const players = mockPlayers
        .filter((p) => p.isMyClub)
        .map((p) => ({
          uid: p.uid,
          uniqueId: p.uniqueId,
          name: p.name,
          position: p.position,
          positions: p.position.split(",").map((x) => x.trim()),
          age: p.age,
          ca: p.ca,
          pa: p.pa,
          condition: 96,
          sharpness: 92,
          morale: "Superb",
          fatigue: 12,
          injury: p.uid === 5008 ? "Tight Hamstring" : null,
          wage: p.wage,
          contractEnd: p.contractEnd,
          bestRole: p.bestRole,
          bestRoleScore: p.bestRoleScore,
          squadUnit: "senior" as const,
        }));
      const dto: SquadDto = {
        clubUid: 1001,
        clubUniqueId: 100100,
        clubName: "Atlético Lusitano",
        formation: "4-3-3 DM Wide",
        players,
      };
      return dto as T;
    }

    case "squad_best_xi": {
      const dto: SquadBestXiDto = {
        formation: String(args?.formation ?? "4-3-3 DM Wide"),
        averageScore: 84.6,
        starters: [],
        bench: [],
      };
      return dto as T;
    }

    case "squad_bulk_presets": {
      const list: SquadBulkPresetDto[] = [
        {
          id: "heal-all",
          name: "Heal Minor Knocks",
          description: "Clear active injuries across selected squad players.",
          category: "medical",
          destructive: true,
        },
        {
          id: "max-fitness",
          name: "Restore Match Sharpness",
          description: "Set condition and sharpness to 100%.",
          category: "fitness",
          destructive: true,
        },
      ];
      return list as T;
    }

    case "squad_bulk_apply":
      return { applied: true, affectedCount: (args?.playerUids as number[])?.length ?? 0 } as T;

    case "fixtures_read": {
      const dto: FixturesDto = {
        clubName: "Atlético Lusitano",
        upcoming: [
          {
            id: "fx-1",
            date: "2028-11-21",
            competition: "Primeira Divisão",
            competitionDbId: 7001,
            homeClub: "Sporting Ribatejo",
            homeClubUid: 1005,
            homeClubUniqueId: 100500,
            awayClub: "Atlético Lusitano",
            awayClubUid: 1001,
            awayClubUniqueId: 100100,
            homeGoals: null,
            awayGoals: null,
            played: false,
            isManagedHome: false,
            result: null,
          },
          {
            id: "fx-2",
            date: "2028-11-26",
            competition: "Champions Cup",
            competitionDbId: 7002,
            homeClub: "Atlético Lusitano",
            homeClubUid: 1001,
            homeClubUniqueId: 100100,
            awayClub: "Real Valência Norte",
            awayClubUid: 1002,
            awayClubUniqueId: 100200,
            homeGoals: null,
            awayGoals: null,
            played: false,
            isManagedHome: true,
            result: null,
          },
        ],
        recent: [
          {
            id: "fx-0",
            date: "2028-11-10",
            competition: "Primeira Divisão",
            competitionDbId: 7001,
            homeClub: "Atlético Lusitano",
            homeClubUid: 1001,
            homeClubUniqueId: 100100,
            awayClub: "Nordic FC",
            awayClubUid: 1003,
            awayClubUniqueId: 100300,
            homeGoals: 3,
            awayGoals: 1,
            played: true,
            isManagedHome: true,
            result: "W",
          },
        ],
      };
      return dto as T;
    }

    case "compare_snapshots": {
      const dto: CompareSnapshotsDto = {
        leftSnapshotId: 98,
        rightSnapshotId: 101,
        leftDate: "2028-08-29",
        rightDate: "2028-11-18",
        totalChanges: 2,
        changes: [
          {
            entityKind: "player",
            uid: 5001,
            uniqueId: 2005001,
            name: "Diogo Mendes",
            field: "CA",
            before: "149",
            after: "152",
            delta: 3,
          },
          {
            entityKind: "player",
            uid: 5008,
            uniqueId: 2005008,
            name: "João Batista",
            field: "CA",
            before: "119",
            after: "124",
            delta: 5,
          },
        ],
      };
      return dto as T;
    }

    case "tables_list": {
      const list: CatalogTableSummaryDto[] = [
        { name: "players", rowCount: 68420, compressedBytes: 18_400_000, columns: ["uid", "name", "club_uid", "ca", "pa"] },
        { name: "clubs", rowCount: 4120, compressedBytes: 1_900_000, columns: ["uid", "name", "nation", "reputation"] },
        { name: "staff", rowCount: 22180, compressedBytes: 5_200_000, columns: ["uid", "name", "job", "ca"] },
      ];
      return list as T;
    }

    case "table_read": {
      const dto: TableReadResultDto = {
        tableName: String(args?.tableName ?? "players"),
        totalRows: mockPlayers.length,
        columns: ["uid", "name", "clubName", "position", "ca", "pa"],
        rows: mockPlayers.map((p) => ({
          uid: p.uid,
          name: p.name,
          clubName: p.clubName,
          position: p.position,
          ca: p.ca,
          pa: p.pa,
        })),
      };
      return dto as T;
    }

    case "newgens_read": {
      const dto: NewGensDto = {
        total: 1,
        rows: [
          {
            uid: 5008,
            uniqueId: 2005008,
            name: "João Batista",
            clubName: "Atlético Lusitano",
            nationality: "Portugal",
            position: "D (R), WB (R)",
            age: 18,
            ca: 124,
            pa: 174,
            intakeYear: 2027,
            personality: "Driven",
            hasFace: false,
          },
        ],
      };
      return dto as T;
    }

    case "player_edit_fields":
      return [] as T;
    case "player_edit_apply_fields":
      return { applied: true, edits: 1 } as T;
    case "player_shortlist_sync_live":
      return { liveCount: 0, matched: 0, added: 0 } as T;
    case "squad_writable_fields":
      return [
        { key: "condition", label: "Condition", group: "Match readiness", min: 0, max: 10000, step: 100 },
        { key: "match_sharpness", label: "Match sharpness", group: "Match readiness", min: 0, max: 10000, step: 100 },
        { key: "ability.current", label: "Current ability", group: "Ability", min: 1, max: 200, step: 1 },
      ] as T;
    case "squad_bulk_preset_save":
    case "squad_bulk_preset_delete":
      return [] as T;
    case "table_seasons":
      return [2027, 2026] as T;
    case "fixture_match_stats_read":
      return [] as T;
    case "competitions_read":
      return {
        managedClubUid: 1487,
        managedClubName: "SL Benfica",
        tables: [],
        topScorers: [],
        topAssists: [],
        topRated: [],
      } as T;
    case "newgen_discover_packs":
      return [] as T;
    case "newgen_choose_manifest":
    case "newgen_choose_pack":
    case "newgen_choose_face":
      return null as T;
    case "newgen_scan":
      return {
        snapshotId: 1,
        packPath: "",
        manifestPath: "",
        summary: { totalPlayers: 0, verified: 0, unknown: 0, images: 0, assigned: 0, manual: 0, unassigned: 0, clubsAssignedTotal: {} },
        rows: [],
        clubs: [],
        offset: 0,
        limit: 50,
        syncWouldChange: false,
        syncSwitchCareer: false,
        syncError: null,
      } as T;
    case "newgen_team_rows":
      return [] as T;
    case "newgen_plan":
      return { planId: "mock-plan", mutation: "import", switchCareer: false, wouldChange: false, result: {} } as T;
    case "newgen_apply":
      return { mutation: "import", graphicsChanged: false, restored: false, changed: 0, result: {} } as T;
    case "newgen_reveal_pack":
      return { opened: "" } as T;
    case "chat_authenticate":
      return { ok: true } as T;

    case "manage_catalog":
      return mockManageTools as T;

    case "manage_live_probe":
      return { ...mockLiveProbe, probedAt: Date.now() } as T;

    case "manage_action_run":
      return {
        ok: true,
        tool: String(args?.tool ?? ""),
        preview: Boolean(args?.preview ?? true),
        summary: `Simulated ${args?.preview ? "preview" : "execution"} of ${String(args?.tool ?? "")}.`,
        payload: args?.args ?? {},
      } as T;

    case "manage_doctor": {
      const dto: ManageDoctorDto = {
        healthy: true,
        checks: [
          { name: "FmAgent TCP Bridge", status: "ok", detail: "Reachable via local bridge" },
          { name: "Catalog SQLite", status: "ok", detail: "3 snapshots indexed (WAL mode)" },
          { name: "OpenCode ACP", status: "ok", detail: "opencode 1.3.2 detected on PATH" },
        ],
      };
      return dto as T;
    }

    case "manage_setup_plugin":
      return { installed: true, path: "/game/BepInEx/plugins/FmAgent.dll", message: "Plugin verified." } as T;

    case "preferences_get":
      return mockPrefs as T;

    case "preferences_save": {
      mockPrefs = { ...mockPrefs, ...(args?.preferences as PreferencesDto) };
      return mockPrefs as T;
    }

    case "compare_table_rows":
      return [] as T;

    case "graphics_rescan":
      return { scannedPacks: 2, totalAssets: 14_820 } as T;

    case "graphics_choose_folder":
      return { folder: null, scannedPacks: 2, totalAssets: 14_820, folders: [] } as T;

    case "chat_agents_status":
      return mockAgents as T;

    case "chat_session_start": {
      const agent = (args?.agent as ChatAgentId) ?? "opencode";
      const existing = mockConversations.get("conv-initial");
      if (existing) {
        existing.agent = agent;
        return structuredClone(existing) as T;
      }
      const created: ChatSessionDto = {
        conversationId: `conv-${Date.now()}`,
        title: "New conversation",
        agent,
        sessionId: `acp-mock-${Date.now()}`,
        readOnly: true,
        proposalsEnabled: mockPrefs.chat.proposals,
        fogOfWar: mockPrefs.fogOfWar,
        configOptions: structuredClone(mockConfigOptions),
        availableCommands: ["compact", "context", "usage", "cost"],
        entries: [],
        usage: { used: 2_100, size: 200_000 },
      };
      mockConversations.set(created.conversationId, created);
      return structuredClone(created) as T;
    }

    case "chat_new_conversation": {
      const agent = (args?.agent as ChatAgentId) ?? "opencode";
      const created: ChatSessionDto = {
        conversationId: `conv-${Date.now()}`,
        title: "New conversation",
        agent,
        sessionId: `acp-mock-${Date.now()}`,
        readOnly: true,
        proposalsEnabled: mockPrefs.chat.proposals,
        fogOfWar: mockPrefs.fogOfWar,
        configOptions: structuredClone(mockConfigOptions),
        availableCommands: ["compact", "context", "usage", "cost"],
        entries: [],
        usage: { used: 1_800, size: 200_000 },
      };
      mockConversations.set(created.conversationId, created);
      return structuredClone(created) as T;
    }

    case "chat_send": {
      const convId = String(args?.conversationId ?? "conv-initial");
      const text = String(args?.text ?? "");
      simulateOpenCodeReply(convId, text);
      return { accepted: true } as T;
    }

    case "chat_cancel": {
      activeCancelToken++;
      emitMock<ChatStreamEvent>("chat:event", { type: "turn_end", reason: "cancelled" });
      return { cancelled: true } as T;
    }

    case "chat_set_option": {
      const convId = String(args?.conversationId ?? "conv-initial");
      const optionId = String(args?.optionId ?? "");
      const valueId = String(args?.valueId ?? "");
      const conv = mockConversations.get(convId);
      if (conv) {
        const opt = conv.configOptions.find((o) => o.id === optionId);
        if (opt) opt.currentValue = valueId;
        return { ok: true, configOptions: structuredClone(conv.configOptions) } as T;
      }
      return { ok: true } as T;
    }

    case "chat_answer_permission":
      return { ok: true } as T;

    case "chat_history_list": {
      const summaries: ChatConversationSummaryDto[] = Array.from(mockConversations.values())
        .map((c, idx) => ({
          id: c.conversationId,
          title: c.title,
          agent: c.agent,
          careerKey: "atletico-lusitano",
          updatedAt: now - idx * 1000 * 60 * 35,
          messageCount: c.entries.filter((e) => e.kind === "question").length,
        }))
        .sort((a, b) => b.updatedAt - a.updatedAt);
      return summaries as T;
    }

    case "chat_conversation_open": {
      const id = String(args?.conversationId ?? "conv-initial");
      const conv = mockConversations.get(id) ?? Array.from(mockConversations.values())[0];
      return structuredClone(conv) as T;
    }

    case "chat_conversation_delete": {
      const id = String(args?.conversationId ?? "");
      mockConversations.delete(id);
      return { deleted: true } as T;
    }

    default:
      throw new Error(`Unknown mock IPC command: ${cmd}`);
  }
}
