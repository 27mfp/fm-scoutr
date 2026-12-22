import { describe, expect, test } from "bun:test";
import {
  formatBytes,
  formatGameDate,
  formatMoney,
  formatWage,
  initialsFor,
  wagePeriodMultiplier,
  wagePeriodSuffix,
} from "../src/lib/theme";

describe("theme formatting helpers", () => {
  test("wagePeriodMultiplier scales weekly, monthly, and yearly accurately", () => {
    expect(wagePeriodMultiplier("weekly")).toBe(1);
    expect(wagePeriodMultiplier("monthly")).toBeCloseTo(52 / 12, 5);
    expect(wagePeriodMultiplier("yearly")).toBe(52);
  });

  test("formatWage applies period multiplier and suffix", () => {
    const weekly = formatWage(10_000, "weekly", { currencyCode: "EUR", scale: 1 });
    const yearly = formatWage(10_000, "yearly", { currencyCode: "EUR", scale: 1 });
    expect(weekly).toBe("EUR 10K/wk");
    expect(weekly).toEndWith(wagePeriodSuffix("weekly"));
    expect(yearly).toBe("EUR 520K/yr");
    expect(yearly).toEndWith(wagePeriodSuffix("yearly"));
    expect(formatWage(null, "weekly")).toBe("—");
  });

  test("formatMoney handles compact billions, millions, thousands, and null", () => {
    expect(formatMoney(15_500_000, { currencyCode: "EUR", scale: 1 })).toBe("EUR 15.5M");
    expect(formatMoney(450_000, { currencyCode: "EUR", scale: 1 })).toBe("EUR 450K");
    expect(formatMoney(1_500_000_000, { currencyCode: "EUR", scale: 1 })).toBe("EUR 1.50B");
    expect(formatMoney(null)).toBe("—");
  });

  test("formatGameDate respects european, american, long, and iso styles", () => {
    expect(formatGameDate("2026-08-14", "european")).toBe("14/08/2026");
    expect(formatGameDate("2026-08-14", "american")).toBe("08/14/2026");
    expect(formatGameDate("2026-08-14", "long")).toBe("14 Aug 2026");
    expect(formatGameDate("2026-08-14", "iso")).toBe("2026-08-14");
    expect(formatGameDate(null, "european")).toBe("—");
  });

  test("initialsFor and formatBytes handle edge cases", () => {
    expect(initialsFor("SL Benfica")).toBe("SB");
    expect(initialsFor("Schalke 04")).toBe("S0");
    expect(initialsFor("Vitinha")).toBe("VI");
    expect(initialsFor(null)).toBe("??");
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1024 * 1024)).toBe("1.0 MB");
  });
});
