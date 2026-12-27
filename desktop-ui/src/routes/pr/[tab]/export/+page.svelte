<script lang="ts">
  import { getNavigator } from "$lib/nav/navigator";
  import ExportReviewView from "$lib/components/ExportReviewView.svelte";

  const nav = getNavigator();
</script>

<ExportReviewView onBack={() => void nav.leave()} />
