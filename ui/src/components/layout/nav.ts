import {
  Activity,
  Building2,
  Calendar,
  Database,
  GitCompareArrows,
  HardDrive,
  Home,
  Settings,
  Shield,
  Sparkles,
  UserCheck,
  Users,
  type LucideIcon,
} from "lucide-react";
import type { ViewId } from "@/lib/ipc";
import type { MessageKey } from "@/lib/i18n";

export interface NavItemDef {
  id: ViewId;
  labelKey: MessageKey;
  icon: LucideIcon;
  shortcut?: string;
  altDigit?: string;
}

export interface NavGroupDef {
  id: "career" | "scouting" | "system";
  labelKey: MessageKey;
  items: NavItemDef[];
}

export const NAV_GROUPS: NavGroupDef[] = [
  {
    id: "career",
    labelKey: "nav.group.career",
    items: [
      { id: "home", labelKey: "view.home", icon: Home, shortcut: "Alt+1", altDigit: "1" },
      { id: "squad", labelKey: "view.squad", icon: Shield, shortcut: "Alt+2", altDigit: "2" },
      { id: "fixtures", labelKey: "view.fixtures", icon: Calendar, shortcut: "Alt+3", altDigit: "3" },
      { id: "manage", labelKey: "view.manage", icon: Activity, shortcut: "Alt+4", altDigit: "4" },
    ],
  },
  {
    id: "scouting",
    labelKey: "nav.group.scouting",
    items: [
      { id: "players", labelKey: "view.players", icon: Users, shortcut: "Alt+5", altDigit: "5" },
      { id: "staff", labelKey: "view.staff", icon: UserCheck, shortcut: "Alt+6", altDigit: "6" },
      { id: "clubs", labelKey: "view.clubs", icon: Building2, shortcut: "Alt+7", altDigit: "7" },
      { id: "compare", labelKey: "view.compare", icon: GitCompareArrows, shortcut: "Alt+8", altDigit: "8" },
    ],
  },
  {
    id: "system",
    labelKey: "nav.group.system",
    items: [
      { id: "saves", labelKey: "view.saves", icon: HardDrive, shortcut: "Alt+9", altDigit: "9" },
      { id: "tables", labelKey: "view.tables", icon: Database, shortcut: "Alt+0", altDigit: "0" },
      { id: "newgens", labelKey: "view.newgens", icon: Sparkles, shortcut: "Alt+N", altDigit: "n" },
      { id: "settings", labelKey: "view.settings", icon: Settings, shortcut: "Alt+,", altDigit: "," },
    ],
  },
];

export const ALL_NAV_ITEMS: NavItemDef[] = NAV_GROUPS.flatMap((g) => g.items);

export const ALT_DIGIT_TO_VIEW: Record<string, ViewId> = {
  "1": "home",
  "2": "squad",
  "3": "fixtures",
  "4": "manage",
  "5": "players",
  "6": "staff",
  "7": "clubs",
  "8": "compare",
  "9": "saves",
  "0": "tables",
  n: "newgens",
  ",": "settings",
};
