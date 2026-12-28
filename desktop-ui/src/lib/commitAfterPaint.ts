// ADR 0175
export function shouldCommitWrapColsImmediately(
  next: number | null,
  committed: number | null,
): boolean {
  return committed === null && next !== null;
}

export function scheduleAfterPaint(cb: () => void): () => void {
  let inner = 0;
  const outer = requestAnimationFrame(() => {
    inner = requestAnimationFrame(cb);
  });
  return () => {
    cancelAnimationFrame(outer);
    if (inner) cancelAnimationFrame(inner);
  };
}
