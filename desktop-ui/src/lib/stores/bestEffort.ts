export function bestEffort(write: () => void): boolean {
  try {
    write();
    return true;
  } catch {
    return false;
  }
}
