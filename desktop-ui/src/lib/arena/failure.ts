import { asErError } from "$lib/protocol/client";

export function arenaFailure(e: unknown): Error {
  return new Error(asErError(e).message, { cause: e });
}

export function isCostRefusal(failure: unknown): boolean {
  const cause = failure instanceof Error && failure.cause !== undefined ? failure.cause : failure;
  return asErError(cause).kind === "cost_limit";
}
