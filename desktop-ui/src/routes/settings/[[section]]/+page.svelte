<script lang="ts">
  import type { Snapshot } from "@sveltejs/kit";
  import { page } from "$app/state";
  import SettingsPage from "$lib/components/settings/SettingsPage.svelte";
  import { getNavigator } from "$lib/nav/navigator";

  const nav = getNavigator();
  let settings = $state<ReturnType<typeof SettingsPage> | null>(null);

  export const snapshot: Snapshot<number> = {
    capture: () => settings?.scrollPosition() ?? 0,
    restore: (top) => settings?.restoreScroll(top),
  };
</script>

<SettingsPage
  bind:this={settings}
  section={page.params.section}
  onSection={(section) => void nav.go({ to: "settings", section }, { replace: true })}
  onBack={() => void nav.leave()}
/>
