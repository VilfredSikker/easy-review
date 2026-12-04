export function devHeightProbeOn(): boolean {
  return globalThis.localStorage?.getItem("erDevHeightProbe") === "1";
}
