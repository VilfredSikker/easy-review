import { describe, expect, it } from "bun:test";
import { BOOT_LOG_CAPACITY, BootLog, type BootEntry } from "./bootLog";

function setup(capacity?: number) {
  const plugin: string[] = [];
  const log = new BootLog((level, text) => plugin.push(`${level}:${text}`), capacity);
  return { log, plugin };
}

describe("BootLog", () => {
  it("writes to the plugin log at once and holds the entry until a sink attaches", () => {
    const { log, plugin } = setup();
    log.write("error", "window", "ledger failed", "[window] ledger failed");
    expect(plugin).toEqual(["error:[window] ledger failed"]);
    expect(log.buffered).toEqual([{ level: "error", source: "window", message: "ledger failed" }]);
  });

  it("drains the buffer into the sink in order, then forwards", () => {
    const { log } = setup();
    log.write("warn", "console", "first");
    log.write("error", "promise", "second");
    const seen: BootEntry[] = [];
    log.attach((level, source, message) => seen.push({ level, source, message }));
    log.write("error", "console", "third");
    expect(seen.map((e) => e.message)).toEqual(["first", "second", "third"]);
    expect(log.buffered).toEqual([]);
  });

  it("keeps only the newest entries while nothing is attached", () => {
    const { log } = setup(3);
    for (const n of [1, 2, 3, 4, 5]) log.write("warn", "console", `northwind ${n}`);
    expect(log.buffered.map((e) => e.message)).toEqual(["northwind 3", "northwind 4", "northwind 5"]);
    expect(BOOT_LOG_CAPACITY).toBe(200);
  });

  it("buffers again once its sink detaches", () => {
    const { log } = setup();
    const seen: string[] = [];
    const detach = log.attach((_level, _source, message) => seen.push(message));
    detach();
    log.write("warn", "console", "after");
    expect(seen).toEqual([]);
    expect(log.buffered.map((e) => e.message)).toEqual(["after"]);
  });
});
