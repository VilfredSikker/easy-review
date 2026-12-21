import type { ErError } from "$lib/protocol/generated/ErError";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import type { TabSummary } from "$lib/pageTypes";
import { repoSetupKey } from "$lib/repoSetup";
import type { ResourceStore } from "./resourceStore";

interface RepoSetupAdapterDeps {
  store: Pick<ResourceStore, "get" | "show" | "send">;
  activeTab: () => Pick<TabSummary, "repo_root"> | null;
  report: (message: string) => void;
}

function message(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as ErError).message);
  return String(e);
}

export class RepoSetupAdapter {
  private shown: { root: string; release: () => void } | null = null;
  private readonly checked = new Set<string>();

  constructor(private readonly deps: RepoSetupAdapterDeps) {}

  follow(): void {
    const root = this.root();
    if (this.shown?.root === root) return;
    this.shown?.release();
    this.shown = root ? { root, release: this.deps.store.show(repoSetupKey(root)) } : null;
    if (root && !this.checked.has(root)) {
      this.checked.add(root);
      void this.send("check_repo_setup", root);
    }
  }

  get setup(): RepoSetup | null {
    const root = this.root();
    if (!root) return null;
    const held = this.deps.store.get(repoSetupKey(root))?.value;
    return held?.kind === "repo_setup" ? held : null;
  }

  start(): Promise<boolean> {
    return this.act("start_repo_setup");
  }

  dismiss(): Promise<boolean> {
    return this.act("dismiss_repo_setup");
  }

  accept(): Promise<boolean> {
    return this.act("accept_repo_setup");
  }

  private act(kind: "start_repo_setup" | "dismiss_repo_setup" | "accept_repo_setup"): Promise<boolean> {
    const root = this.root();
    return root ? this.send(kind, root) : Promise.resolve(false);
  }

  private async send(
    kind: "check_repo_setup" | "start_repo_setup" | "dismiss_repo_setup" | "accept_repo_setup",
    root: string,
  ): Promise<boolean> {
    try {
      await this.deps.store.send({ kind, root });
      return true;
    } catch (e) {
      this.deps.report(`Repo setup: ${message(e)}`);
      return false;
    }
  }

  private root(): string {
    return this.deps.activeTab()?.repo_root ?? "";
  }
}
