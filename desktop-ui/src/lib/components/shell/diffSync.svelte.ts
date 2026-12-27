import { app } from "$lib/stores/app.svelte";

let syncing = $state(false);

export const diffSync = {
  get syncing(): boolean {
    return syncing;
  },

  async sync(): Promise<void> {
    if (syncing) return;
    syncing = true;
    try {
      await app.cmd("force_refresh_diff");
    } finally {
      syncing = false;
    }
  },
};
