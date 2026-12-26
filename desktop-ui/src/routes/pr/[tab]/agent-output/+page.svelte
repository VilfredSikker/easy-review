<script lang="ts">
  import { getNavigator } from "$lib/nav/navigator";
  import AgentOutputView from "$lib/components/AgentOutputView.svelte";

  const nav = getNavigator();
</script>

<AgentOutputView onBack={() => void nav.leave()} />
