import { describe, expect, it } from "bun:test";
import { splitAddress } from "./browserUrl";

describe("splitAddress", () => {
  it("keeps the host apart from the path, query and hash", () => {
    expect(splitAddress("http://localhost:5173/a/b?x=1#top")).toEqual({
      host: "localhost:5173",
      rest: "/a/b?x=1#top",
    });
  });

  it("takes a bare host or an empty address whole", () => {
    expect(splitAddress("localhost:3000")).toEqual({ host: "localhost:3000", rest: "" });
    expect(splitAddress("")).toEqual({ host: "", rest: "" });
  });
});
