export function makeScrollThrottle(onFrame: (top: number) => void): (top: number) => void {
  let pending = false;
  let latest = 0;
  return function throttled(top: number): void {
    latest = top;
    if (!pending) {
      pending = true;
      requestAnimationFrame(() => {
        onFrame(latest);
        pending = false;
      });
    }
  };
}
