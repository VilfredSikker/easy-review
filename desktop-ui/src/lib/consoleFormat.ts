export function formatConsoleArgs(args: readonly unknown[]): string {
  return args.map(formatConsoleArg).join(" ");
}

function formatConsoleArg(arg: unknown): string {
  if (typeof arg === "string") return arg;
  if (arg instanceof Error) return arg.message || arg.name;
  try {
    return JSON.stringify(arg) ?? String(arg);
  } catch {
    return String(arg);
  }
}
