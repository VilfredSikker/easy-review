<script lang="ts">
  import type { RepoSetupSettings } from "$lib/protocol/generated/RepoSetupSettings";
  import type { RepoSetupSettingsPatch } from "$lib/protocol/generated/RepoSetupSettingsPatch";

  interface Props {
    settings: RepoSetupSettings;
    onsave: (patch: Partial<RepoSetupSettingsPatch>) => Promise<boolean>;
  }

  const { settings, onsave }: Props = $props();

  async function flip(input: HTMLInputElement) {
    const wanted = input.checked;
    if (!(await onsave({ githubFeedbackAgentPass: wanted }))) input.checked = !wanted;
  }
</script>

<section class="grid gap-3 rounded-[10px] border border-line bg-surface px-5 py-4" aria-label="GitHub feedback">
  <h2 class="m-0 text-[15px] font-semibold text-fg">GitHub feedback</h2>
  <label class="flex items-start gap-2.5 text-[13px] leading-normal text-fg">
    <input
      type="checkbox"
      class="mt-0.5 h-4 w-4 shrink-0 accent-accent"
      checked={settings.githubFeedbackAgentPass}
      onchange={(e) => void flip(e.currentTarget)}
    />
    <span>
      Send replies to your agent
      <span class="block text-[12px] text-muted">
        When you run the GitHub feedback step, excerpts of trusted people's replies to er's comments go to your
        configured agent CLI and its model provider, read-only. Votes are counted without it.
      </span>
    </span>
  </label>
</section>
