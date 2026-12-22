/**
 * Scoutr Tactical Slate theme utilities, FM attribute color helpers,
 * numeric/date formatters, and initials generator.
 */

export type ThemeMode = "dark" | "light" | "system";
export type DateStyle = "european" | "iso" | "american" | "long";
export type TimeStyle = "twenty_four" | "twelve";
export type WagePeriod = "as_stored" | "weekly" | "monthly" | "yearly";

export function resolveTheme(mode: ThemeMode): "dark" | "light" {
  if (mode === "system") {
    if (typeof window !== "undefined" && window.matchMedia) {
      return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
    }
    return "dark";
  }
  return mode;
}

export function applyTheme(mode: ThemeMode): "dark" | "light" {
  const resolved = resolveTheme(mode);
  if (typeof document !== "undefined") {
    const root = document.documentElement;
    root.classList.remove("dark", "light");
    root.classList.add(resolved);
  }
  return resolved;
}

export function subscribeSystemTheme(
  onChange: (resolved: "dark" | "light") => void
): () => void {
  if (typeof window === "undefined" || !window.matchMedia) return () => {};
  const mq = window.matchMedia("(prefers-color-scheme: light)");
  const handler = () => onChange(mq.matches ? "light" : "dark");
  mq.addEventListener("change", handler);
  return () => mq.removeEventListener("change", handler);
}

export function applyUiScale(scale: number): void {
  if (typeof document === "undefined") return;
  const clamped = Math.min(2.0, Math.max(0.75, Number.isFinite(scale) ? scale : 1.0));
  document.documentElement.style.fontSize = `${Math.round(clamped * 16 * 100) / 100}px`;
}

/**
 * FM 1–20 attribute semantic text color class:
 *   1–5:   muted zinc
 *   6–10:  slate
 *   11–14: sky / cyan
 *   15–17: emerald
 *   18–20: vibrant gold / mint
 */
export function attrColorClass(val: number | null | undefined): string {
  if (val == null || Number.isNaN(val)) return "text-muted-foreground/50";
  if (val >= 18) return "text-amber-600 dark:text-amber-300 font-semibold";
  if (val >= 15) return "text-emerald-600 dark:text-emerald-400 font-semibold";
  if (val >= 11) return "text-sky-600 dark:text-sky-400 font-medium";
  if (val >= 6) return "text-slate-600 dark:text-slate-300";
  return "text-zinc-500 dark:text-zinc-400";
}

/**
 * Compact tinted badge styling for FM 1–20 attributes (high-legibility on both themes).
 */
export function attrBadgeClass(val: number | null | undefined): string {
  if (val == null || Number.isNaN(val)) {
    return "bg-muted/40 text-muted-foreground border-transparent";
  }
  if (val >= 18) {
    return "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30 dark:border-amber-400/30 font-semibold";
  }
  if (val >= 15) {
    return "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30 dark:border-emerald-400/30 font-semibold";
  }
  if (val >= 11) {
    return "bg-sky-500/12 text-sky-700 dark:text-sky-300 border-sky-500/25 dark:border-sky-400/25 font-medium";
  }
  if (val >= 6) {
    return "bg-slate-500/10 text-slate-700 dark:text-slate-300 border-slate-400/20 dark:border-slate-400/15";
  }
  return "bg-zinc-500/10 text-zinc-500 border-zinc-500/15";
}

/**
 * Match rating color helper (0.0 – 10.0).
 */
export function ratingColorClass(rating: number | null | undefined): string {
  if (rating == null || Number.isNaN(rating)) return "text-muted-foreground";
  if (rating >= 7.5) return "text-emerald-600 dark:text-emerald-400 font-semibold";
  if (rating >= 6.9) return "text-sky-600 dark:text-sky-400 font-medium";
  if (rating >= 6.4) return "text-slate-600 dark:text-slate-300";
  return "text-rose-600 dark:text-rose-400";
}

/**
 * CA/PA tier helper for scouting indicators.
 */
export function abilityColorClass(ability: number | null | undefined): string {
  if (ability == null || Number.isNaN(ability)) return "text-muted-foreground";
  if (ability >= 165) return "text-amber-600 dark:text-amber-300 font-semibold";
  if (ability >= 145) return "text-emerald-600 dark:text-emerald-400 font-semibold";
  if (ability >= 125) return "text-sky-600 dark:text-sky-400 font-medium";
  if (ability >= 100) return "text-slate-600 dark:text-slate-300";
  return "text-zinc-500";
}

/**
 * Format raw monetary amounts consistently with Scoutr's preferences.
 */
export function formatMoney(
  amount: number | null | undefined,
  opts?: { currencyCode?: string; scale?: number; suffix?: string }
): string {
  if (amount == null || Number.isNaN(amount)) return "—";
  const scaled = amount * (opts?.scale ?? 1);
  const abs = Math.abs(scaled);
  const sign = scaled < 0 ? "-" : "";
  const prefix = opts?.currencyCode ? `${opts.currencyCode} ` : "€";
  const suffix = opts?.suffix ?? "";

  if (abs >= 1_000_000_000) {
    return `${sign}${prefix}${(abs / 1_000_000_000).toFixed(2)}B${suffix}`;
  }
  if (abs >= 1_000_000) {
    return `${sign}${prefix}${(abs / 1_000_000).toFixed(abs >= 10_000_000 ? 1 : 2)}M${suffix}`;
  }
  if (abs >= 1_000) {
    return `${sign}${prefix}${Math.round(abs / 1_000)}K${suffix}`;
  }
  return `${sign}${prefix}${Math.round(abs).toLocaleString()}${suffix}`;
}

export function wagePeriodSuffix(period: WagePeriod): string {
  switch (period) {
    case "weekly":
      return "/wk";
    case "monthly":
      return "/mo";
    case "yearly":
      return "/yr";
    default:
      return "";
  }
}

export function wagePeriodMultiplier(period: WagePeriod): number {
  switch (period) {
    case "monthly":
      return 52 / 12;
    case "yearly":
      return 52;
    default:
      return 1;
  }
}

/**
 * Format a stored weekly wage according to the user's wagePeriod, currency, and scale
 * (matching Rust `Preferences::wage` — scales monthly by 52/12 and yearly by 52).
 */
export function formatWage(
  weeklyWage: number | null | undefined,
  period: WagePeriod,
  opts?: { currencyCode?: string; scale?: number }
): string {
  if (weeklyWage == null || Number.isNaN(weeklyWage)) return "—";
  const scaled = weeklyWage * wagePeriodMultiplier(period);
  return formatMoney(scaled, {
    currencyCode: opts?.currencyCode,
    scale: opts?.scale,
    suffix: wagePeriodSuffix(period),
  });
}

export function formatCompactNumber(n: number | null | undefined): string {
  if (n == null || Number.isNaN(n)) return "—";
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(n >= 10_000 ? 0 : 1)}k`;
  return String(n);
}

const MONTHS_SHORT = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/**
 * Format an in-game calendar date (YYYY-MM-DD) without timezone shifting.
 */
export function formatGameDate(isoDate: string | null | undefined, style: DateStyle = "european"): string {
  if (!isoDate) return "—";
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate);
  if (!m) return isoDate;
  const [, yyyy, mm, dd] = m;
  const monthIdx = Number(mm) - 1;
  switch (style) {
    case "iso":
      return `${yyyy}-${mm}-${dd}`;
    case "american":
      return `${mm}/${dd}/${yyyy}`;
    case "long":
      return `${Number(dd)} ${MONTHS_SHORT[monthIdx] ?? mm} ${yyyy}`;
    case "european":
    default:
      return `${dd}/${mm}/${yyyy}`;
  }
}

export function formatRelativeTime(isoOrEpoch: string | number | null | undefined, lang: "en" | "pt" = "en"): string {
  if (isoOrEpoch == null) return "—";
  const ts = typeof isoOrEpoch === "number" ? isoOrEpoch : Date.parse(isoOrEpoch);
  if (Number.isNaN(ts)) return String(isoOrEpoch);
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 45) return lang === "pt" ? "agora mesmo" : "just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return lang === "pt" ? `há ${mins} min` : `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return lang === "pt" ? `há ${hrs}h` : `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  return lang === "pt" ? `há ${days}d` : `${days}d ago`;
}

/**
 * Two-character alphanumeric initials matching Scoutr's badge spec:
 * "Schalke 04" -> "S0", "1860 München" -> "1M", "Benfica" -> "BE".
 */
export function initialsFor(name: string | null | undefined): string {
  if (!name) return "??";
  const words = name
    .trim()
    .split(/[\s\-_/.]+/)
    .map((w) => w.replace(/[^a-zA-Z0-9\u00C0-\u024F]/g, ""))
    .filter(Boolean);
  if (words.length === 0) return "??";
  if (words.length === 1) {
    return words[0].slice(0, 2).toUpperCase();
  }
  return `${words[0][0]}${words[1][0]}`.toUpperCase();
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes)) return "—";
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}
