import { describe, expect, test } from "bun:test";
import { ALL_NAV_ITEMS, ALT_DIGIT_TO_VIEW, NAV_GROUPS } from "../src/components/layout/nav";

describe("navigation layout and sequential shortcuts", () => {
  test("all 12 views have unique sequential shortcuts matching sidebar order", () => {
    expect(NAV_GROUPS.length).toBe(3);
    expect(ALL_NAV_ITEMS.length).toBe(12);

    const expectedShortcuts = [
      "Alt+1",
      "Alt+2",
      "Alt+3",
      "Alt+4",
      "Alt+5",
      "Alt+6",
      "Alt+7",
      "Alt+8",
      "Alt+9",
      "Alt+0",
      "Alt+N",
      "Alt+,",
    ];
    expect(ALL_NAV_ITEMS.map((i) => i.shortcut)).toEqual(expectedShortcuts);

    const ids = new Set(ALL_NAV_ITEMS.map((i) => i.id));
    expect(ids.size).toBe(12);

    for (const item of ALL_NAV_ITEMS) {
      expect(item.altDigit).toBeDefined();
      expect(ALT_DIGIT_TO_VIEW[item.altDigit!]).toBe(item.id);
    }
  });
});
