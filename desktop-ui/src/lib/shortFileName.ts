export interface ShortFileName {
  main: string;
  stamp: string;
  version: string;
}

const TIMESTAMPED = /^(\d{8})(\d{6})_(.+)$/;

export function shortFileName(name: string): ShortFileName {
  const m = TIMESTAMPED.exec(name);
  if (!m) return { main: name, stamp: "", version: "" };
  return { main: m[3], stamp: m[2], version: `${m[1]}${m[2]}` };
}

export function baseName(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? path : path.slice(i + 1);
}
