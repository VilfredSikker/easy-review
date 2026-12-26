import { describe, expect, test } from "bun:test";
import { ACK_BATCH_BYTES, checkoutCommand, createAckSender } from "./terminalIo";

describe("checkoutCommand", () => {
  test("hands the shell the branch name as one word", async () => {
    for (const branch of ["feat/login", "fix;touch$IFS|sh", "a$(id)`id`&b", "it's", "''"]) {
      const words = checkoutCommand(branch).replace("git checkout", "printf %s");
      const shell = Bun.spawnSync(["/bin/sh", "-c", words]);
      expect(shell.stdout.toString()).toBe(branch);
    }
  });
});

describe("createAckSender", () => {
  test("reports every drawn byte once, in batches", () => {
    const sent: number[] = [];
    const drawn = createAckSender((bytes) => sent.push(bytes));
    drawn(ACK_BATCH_BYTES - 1);
    expect(sent).toEqual([]);
    drawn(10);
    expect(sent).toEqual([ACK_BATCH_BYTES + 9]);
    drawn(ACK_BATCH_BYTES);
    expect(sent).toEqual([ACK_BATCH_BYTES + 9, ACK_BATCH_BYTES]);
  });
});
