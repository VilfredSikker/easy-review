import { createContext } from "svelte";

export class RepoSetupPanel {
  open = $state(false);
}

export const [getRepoSetupPanel, setRepoSetupPanel] = createContext<RepoSetupPanel>();
