import { asErError } from "$lib/protocol/client";

export function arenaFailure(e: unknown): Error {
  return new Error(asErError(e).message, { cause: e });
}

export function isCostRefusal(failure: Error): boolean {
  return failure.message.includes("exceeds limit");
}
