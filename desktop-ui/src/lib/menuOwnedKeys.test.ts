import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { isMenuOwnedKey } from "./menuOwnedKeys";

const key = (k: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  key: k,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe("isMenuOwnedKey", () => {
  it("owns Ctrl+Tab and Ctrl+Shift+Tab", () => {
    expect(isMenuOwnedKey(key("Tab", { ctrlKey: true }))).toBe(true);
    expect(isMenuOwnedKey(key("Tab", { ctrlKey: true, shiftKey: true }))).toBe(true);
  });

  it("owns Cmd+W and Cmd+Shift+W", () => {
    expect(isMenuOwnedKey(key("w", { metaKey: true }))).toBe(true);
    expect(isMenuOwnedKey(key("W", { metaKey: true, shiftKey: true }))).toBe(true);
  });

  it("leaves Tab, Shift+Tab, Cmd+Tab and Ctrl+W to the page and the terminal", () => {
    expect(isMenuOwnedKey(key("Tab"))).toBe(false);
    expect(isMenuOwnedKey(key("Tab", { shiftKey: true }))).toBe(false);
    expect(isMenuOwnedKey(key("Tab", { metaKey: true }))).toBe(false);
    expect(isMenuOwnedKey(key("w", { ctrlKey: true }))).toBe(false);
    expect(isMenuOwnedKey(key("w"))).toBe(false);
    expect(isMenuOwnedKey(key("w", { metaKey: true, altKey: true }))).toBe(false);
    expect(isMenuOwnedKey(key("Tab", { ctrlKey: true, altKey: true }))).toBe(false);
  });

  it("the terminal hands the menu's keys back to the native menu", () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const source = readFileSync(join(here, "components", "Terminal.svelte"), "utf8");
    expect(source).toMatch(/attachCustomKeyEventHandler\(\(e\) => !isMenuOwnedKey\(e\)\)/);
  });
});
