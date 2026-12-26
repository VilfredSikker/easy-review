<script lang="ts">
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { getTabData } from "$lib/pages/tabData";
  import { LogAdapter } from "$lib/stores/logAdapter";
  import LogView from "$lib/components/LogView.svelte";

  const nav = getNavigator();
  const tab = getTabData();
  const logs = new LogAdapter({ store: getBackend().resources, activeKey: () => tab.key });
</script>

<LogView log={logs.log} loading={logs.loading} onBack={() => void nav.leave()} />
