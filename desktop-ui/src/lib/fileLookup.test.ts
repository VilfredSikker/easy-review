import { describe, expect, it } from "bun:test";
import { fileAtPath, filesByPath } from "./fileLookup";
import type { FileView } from "./pageTypes";

const f = (path: string) => ({ path }) as FileView;

describe("fileLookup", () => {
  it("builds one map per files array", () => {
    const files = [f("a"), f("b")];
    expect(filesByPath(files)).toBe(filesByPath(files));
    expect(filesByPath([...files])).not.toBe(filesByPath(files));
  });

  it("finds a file by path, or null", () => {
    const files = [f("a"), f("b")];
    expect(fileAtPath(files, "b")).toBe(files[1]);
    expect(fileAtPath(files, "c")).toBeNull();
    expect(fileAtPath(undefined, "a")).toBeNull();
  });
});
