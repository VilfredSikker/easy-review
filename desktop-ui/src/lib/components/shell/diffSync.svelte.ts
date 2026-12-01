import { app } from "$lib/stores/app.svelte";

let syncing = $state(false);

export const diffSync = {
  get syncing(): boolean {
    return syncing;
  },

  /** Rebuild the diff against origin. `app.cmd` toasts where it landed and
   *  the Reviewed marks it cleared, for every Sync path alike. */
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
