import { describe, expect, it } from "bun:test";
import { DeleteConfirm } from "./deleteConfirm";

describe("DeleteConfirm", () => {
  it("confirms only a second click on the same entry", () => {
    const deletes = new DeleteConfirm(4000, () => {});
    expect(deletes.confirm("ledger-provider")).toBe(false);
    expect(deletes.confirm("other-provider")).toBe(false);
    expect(deletes.confirm("other-provider")).toBe(true);
    expect(deletes.confirm("other-provider")).toBe(false);
    deletes.reset();
  });

  it("forgets the first click when the window ends", async () => {
    const armed: (string | null)[] = [];
    const deletes = new DeleteConfirm(5, (key) => armed.push(key));
    deletes.confirm("ledger-provider");
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(armed).toEqual(["ledger-provider", null]);
    expect(deletes.confirm("ledger-provider")).toBe(false);
    deletes.reset();
  });
});
