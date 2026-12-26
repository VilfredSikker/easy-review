<script lang="ts">
  import type { RepoSetupSettings } from "$lib/protocol/generated/RepoSetupSettings";
  import type { RepoSetupSettingsPatch } from "$lib/protocol/generated/RepoSetupSettingsPatch";
  import { thresholdFrom } from "./setupModel";

  interface Props {
    settings: RepoSetupSettings;
    perRepo: boolean;
    onsave: (patch: Partial<RepoSetupSettingsPatch>) => Promise<boolean>;
  }

  const { settings, perRepo, onsave }: Props = $props();

  type Toggle = "suggestOnInstructionFiles" | "suggestOnOutOfDateDocs" | "suggestOnFlaggedDocs";

  const toggles: { key: Toggle; label: string; hint: string }[] = [
    {
      key: "suggestOnInstructionFiles",
      label: "An instruction file changes",
      hint: "REVIEW.md, CONTEXT.md, CLAUDE.md, AGENTS.md or an ADR",
    },
    {
      key: "suggestOnOutOfDateDocs",
      label: "A doc's routes change past the threshold",
      hint: "Marks the doc out of date and offers a refresh of that doc only",
    },
    {
      key: "suggestOnFlaggedDocs",
      label: "A review finds a doc out of date",
      hint: "An agent noted something the doc gets wrong",
    },
  ];

  async function flip(key: Toggle, input: HTMLInputElement) {
    const wanted = input.checked;
    if (!(await onsave({ [key]: wanted }))) input.checked = !wanted;
  }

  async function threshold(input: HTMLInputElement) {
    const pct = thresholdFrom(input.value);
    const saved = pct !== null && pct !== settings.staleThresholdPct && (await onsave({ staleThresholdPct: pct }));
    input.value = `${saved ? pct : settings.staleThresholdPct}%`;
  }
</script>

<section class="grid gap-3 rounded-[10px] border border-line bg-surface px-5 py-4" aria-label="When to suggest running it again">
  <h2 class="m-0 text-[15px] font-semibold text-fg">When to suggest running it again</h2>
  <div class="grid gap-x-6 gap-y-3.5 md:grid-cols-2">
    {#each toggles as toggle (toggle.key)}
      <div class="flex items-start gap-2.5">
        <label class="flex flex-1 items-start gap-2.5 text-[13px] leading-normal text-fg">
          <input
            type="checkbox"
            class="mt-0.5 h-4 w-4 shrink-0 accent-accent"
            checked={settings[toggle.key]}
            onchange={(e) => void flip(toggle.key, e.currentTarget)}
          />
          <span>{toggle.label}<span class="block text-[12px] text-muted">{toggle.hint}</span></span>
        </label>
        {#if toggle.key === "suggestOnOutOfDateDocs" && perRepo}
          <input
            type="text"
            class="w-14 rounded-md border border-border bg-bg px-2 py-1 text-right text-[13px] text-fg"
            aria-label="Stale threshold"
            value="{settings.staleThresholdPct}%"
            onchange={(e) => void threshold(e.currentTarget)}
          />
        {/if}
      </div>
    {/each}
  </div>
</section>
