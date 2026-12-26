export type BootLevel = "error" | "warn";

export interface BootEntry {
  level: BootLevel;
  source: string;
  message: string;
}

export type BootSink = (level: BootLevel, source: string, message: string) => void;

export type PluginWrite = (level: BootLevel, text: string) => void;

export const BOOT_LOG_CAPACITY = 200;

export class BootLog {
  private readonly held: BootEntry[] = [];
  private sink: BootSink | null = null;

  constructor(
    private readonly plugin: PluginWrite,
    private readonly capacity = BOOT_LOG_CAPACITY,
  ) {}

  get buffered(): readonly BootEntry[] {
    return this.held;
  }

  write(level: BootLevel, source: string, message: string, pluginText = message): void {
    this.plugin(level, pluginText);
    if (this.sink) {
      this.sink(level, source, message);
      return;
    }
    this.held.push({ level, source, message });
    if (this.held.length > this.capacity) this.held.splice(0, this.held.length - this.capacity);
  }

  attach(sink: BootSink): () => void {
    this.sink = sink;
    for (const entry of this.held.splice(0)) sink(entry.level, entry.source, entry.message);
    return () => {
      if (this.sink === sink) this.sink = null;
    };
  }
}

let installed: BootLog | null = null;

export function installBootLog(plugin: PluginWrite): BootLog {
  installed ??= new BootLog(plugin);
  return installed;
}

export function bootLog(): BootLog | null {
  return installed;
}
