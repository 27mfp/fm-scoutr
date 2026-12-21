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
      { id: "home", labelKey: "view.home", icon: Home, shortcut: "Alt+9", altDigit: "9" },
      { id: "squad", labelKey: "view.squad", icon: Shield, shortcut: "Alt+7", altDigit: "7" },
      { id: "fixtures", labelKey: "view.fixtures", icon: Calendar, shortcut: "Alt+0", altDigit: "0" },
      { id: "manage", labelKey: "view.manage", icon: Activity, shortcut: "Alt+8", altDigit: "8" },
    ],
  },
  {
    id: "scouting",
    labelKey: "nav.group.scouting",
    items: [
      { id: "players", labelKey: "view.players", icon: Users, shortcut: "Alt+1", altDigit: "1" },
      { id: "staff", labelKey: "view.staff", icon: UserCheck, shortcut: "Alt+3", altDigit: "3" },
      { id: "clubs", labelKey: "view.clubs", icon: Building2, shortcut: "Alt+2", altDigit: "2" },
      { id: "compare", labelKey: "view.compare", icon: GitCompareArrows, shortcut: "Alt+4", altDigit: "4" },
    ],
  },
  {
    id: "system",
    labelKey: "nav.group.system",
    items: [
      { id: "saves", labelKey: "view.saves", icon: HardDrive, shortcut: "Alt+5", altDigit: "5" },
      { id: "tables", labelKey: "view.tables", icon: Database, shortcut: "Alt+6", altDigit: "6" },
      { id: "newgens", labelKey: "view.newgens", icon: Sparkles },
      { id: "settings", labelKey: "view.settings", icon: Settings },
    ],
  },
];

export const ALL_NAV_ITEMS: NavItemDef[] = NAV_GROUPS.flatMap((g) => g.items);

export const ALT_DIGIT_TO_VIEW: Record<string, ViewId> = {
  "1": "players",
  "2": "clubs",
  "3": "staff",
  "4": "compare",
  "5": "saves",
  "6": "tables",
  "7": "squad",
  "8": "manage",
  "9": "home",
  "0": "fixtures",
};
