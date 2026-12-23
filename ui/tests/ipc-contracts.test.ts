import { describe, expect, test } from "bun:test";
import { mockInvoke } from "../src/lib/mock-ipc";

describe("IPC adapter & contract smoke checks", () => {
  test("bootstrap and saves_scan return valid shapes", async () => {
    const boot = await mockInvoke<Record<string, unknown>>("app_bootstrap");
    expect(typeof boot.appVersion).toBe("string");
    expect(Array.isArray(boot.saves)).toBe(true);
    expect(Array.isArray(boot.chatAgents)).toBe(true);
  });

  test("player_edit_fields and squad_writable_fields return arrays", async () => {
    const fields = await mockInvoke<Array<Record<string, unknown>>>("player_edit_fields", {
      snapshotId: 1,
      uid: 1,
    });
    expect(Array.isArray(fields)).toBe(true);

    const specs = await mockInvoke<Array<Record<string, unknown>>>("squad_writable_fields");
    expect(Array.isArray(specs)).toBe(true);
  });

  test("competitions_read and newgen_discover_packs resolve cleanly", async () => {
    const comps = await mockInvoke<Record<string, unknown>>("competitions_read", {
      snapshotId: 1,
    });
    expect(Array.isArray(comps.tables)).toBe(true);
    expect(Array.isArray(comps.topScorers)).toBe(true);

    const packs = await mockInvoke<unknown[]>("newgen_discover_packs");
    expect(Array.isArray(packs)).toBe(true);
  });
});
