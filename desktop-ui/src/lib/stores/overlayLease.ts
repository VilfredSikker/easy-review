export interface OverlayLease {
  ready: Promise<void>;
  release: () => void;
}

export function leaseOverlay(
  acquire: () => Promise<{ lease: number }>,
  release: (lease: number) => Promise<void>,
): OverlayLease {
  const granted = acquire().then(
    (grant) => grant.lease,
    () => null,
  );
  let released = false;
  return {
    ready: granted.then(() => {}),
    release: () => {
      if (released) return;
      released = true;
      void granted.then((lease) => {
        if (lease !== null) return release(lease).catch(() => {});
      });
    },
  };
}
