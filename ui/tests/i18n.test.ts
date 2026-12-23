import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { t } from "../src/lib/i18n";

describe("i18n PT-PT and EN parity", () => {
  const src = readFileSync(join(import.meta.dir, "../src/lib/i18n.ts"), "utf-8");
  const enMatch = src.match(/\ben:\s*\{([\s\S]*?)\n  \},/);
  const ptMatch = src.match(/\bpt:\s*\{([\s\S]*?)\n  \},/);

  test("EN and PT dictionaries have identical non-empty keys", () => {
    expect(enMatch).toBeTruthy();
    expect(ptMatch).toBeTruthy();
    const parseKeys = (block: string) =>
      [...block.matchAll(/"([^"]+)":\s*"([^"]*)"/g)].map((m) => [m[1], m[2]] as const);
    const enEntries = parseKeys(enMatch![1]);
    const ptEntries = parseKeys(ptMatch![1]);

    const enKeys = new Set(enEntries.map(([k]) => k));
    const ptKeys = new Set(ptEntries.map(([k]) => k));
    expect([...enKeys].filter((k) => !ptKeys.has(k))).toEqual([]);
    expect([...ptKeys].filter((k) => !enKeys.has(k))).toEqual([]);

    for (const [k, v] of [...enEntries, ...ptEntries]) {
      expect(v.trim().length, `empty translation for ${k}`).toBeGreaterThan(0);
    }
  });

  test("t() interpolates parameters cleanly in EN and PT", () => {
    expect(t("chat.consultedScoutr", "en", { count: 3 })).toContain("3");
    expect(t("chat.consultedScoutr", "pt", { count: 3 })).toContain("3");
    expect(t("view.squad", "pt")).toBe("Plantel");
    expect(t("view.squad", "en")).toBe("Squad");
  });
});
