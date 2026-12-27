import { describe, expect, it } from "bun:test";
import { welcomeFillsWindow, type WelcomeInputs } from "./welcomeVisibility";

const nothing: WelcomeInputs = { loading: false, projects: 0, asked: false };

describe("welcomeFillsWindow", () => {
  it("fills the window when there is nothing to pick from", () => {
    expect(welcomeFillsWindow(nothing)).toBe(true);
  });

  it("stays inside the shell beside the sidebar's projects", () => {
    expect(welcomeFillsWindow({ ...nothing, projects: 2 })).toBe(false);
  });

  it("fills the window when the reader asked for it", () => {
    expect(welcomeFillsWindow({ ...nothing, projects: 2, asked: true })).toBe(true);
  });

  it("waits for the project list before it decides", () => {
    expect(welcomeFillsWindow({ ...nothing, loading: true })).toBe(false);
  });
});
