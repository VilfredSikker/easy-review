import type { Command } from "$lib/protocol/generated/Command";
import type { ErError } from "$lib/protocol/generated/ErError";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import type { RepoSetupSettingsPatch } from "$lib/protocol/generated/RepoSetupSettingsPatch";
import { repoSetupKey } from "$lib/repoSetup";
import type { ResourceStore } from "./resourceStore";

interface RepoSetupAdapterDeps {
  store: Pick<ResourceStore, "read" | "send">;
  root: () => string;
  report: (message: string) => void;
}

type SetupCommand = Extract<
  Command,
  {
    kind:
      | "check_repo_setup"
      | "start_repo_setup"
      | "dismiss_repo_setup"
      | "accept_repo_setup"
      | "read_github_feedback"
      | "set_repo_setup_settings";
  }
>;

function message(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as ErError).message);
  return String(e);
}

export class RepoSetupAdapter {
  private readonly checked = new Set<string>();

  constructor(private readonly deps: RepoSetupAdapterDeps) {}

  check(): void {
    const root = this.deps.root();
    if (!root || this.checked.has(root)) return;
    this.checked.add(root);
    void this.send({ kind: "check_repo_setup", root, fresh: false });
  }

  recheck(): Promise<boolean> {
    const root = this.deps.root();
    if (!root) return Promise.resolve(false);
    this.checked.add(root);
    return this.send({ kind: "check_repo_setup", root, fresh: true });
  }

  get setup(): RepoSetup | null {
    const root = this.deps.root();
    if (!root) return null;
    const held = this.deps.store.read(repoSetupKey(root))?.value;
    return held?.kind === "repo_setup" ? held : null;
  }

  start(): Promise<boolean> {
    const root = this.deps.root();
    const commit = this.setup?.plan?.commit;
    if (!root || !commit) return Promise.resolve(false);
    return this.send({ kind: "start_repo_setup", root, commit });
  }

  readFeedback(): Promise<boolean> {
    return this.act("read_github_feedback");
  }

  dismiss(): Promise<boolean> {
    return this.act("dismiss_repo_setup");
  }

  accept(): Promise<boolean> {
    return this.act("accept_repo_setup");
  }

  setSettings(remote: string, patch: Partial<RepoSetupSettingsPatch>): Promise<boolean> {
    const settings: RepoSetupSettingsPatch = {
      staleThresholdPct: null,
      suggestOnInstructionFiles: null,
      suggestOnOutOfDateDocs: null,
      suggestOnFlaggedDocs: null,
      githubFeedbackAgentPass: null,
      ...patch,
    };
    return this.send({ kind: "set_repo_setup_settings", remote, settings });
  }

  private act(kind: "dismiss_repo_setup" | "accept_repo_setup" | "read_github_feedback"): Promise<boolean> {
    const root = this.deps.root();
    return root ? this.send({ kind, root }) : Promise.resolve(false);
  }

  private async send(command: SetupCommand): Promise<boolean> {
    try {
      await this.deps.store.send(command);
      return true;
    } catch (e) {
      this.deps.report(`Repo setup: ${message(e)}`);
      return false;
    }
  }
}
