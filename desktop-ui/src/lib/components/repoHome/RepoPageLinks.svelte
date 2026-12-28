<script lang="ts">
  import type { RepoPage } from "$lib/nav/routes";
  import type { RepoHomeBadge, RepoPageInfo } from "$lib/repoHomeModel";

  interface Props {
    pages: RepoPageInfo[];
    current: RepoPage | undefined;
    href: (page: RepoPage) => string;
    badges?: Partial<Record<RepoPage, RepoHomeBadge>>;
  }
  const { pages, current, href, badges = {} }: Props = $props();

  const badgeTone = { error: "text-error", warning: "text-warning", accent: "text-accent" } as const;
</script>

<nav class="flex min-w-0 shrink-0 items-center border-b border-line bg-bg px-3.5 py-2" data-testid="repo-page-links">
  <div class="flex min-w-0 gap-0.5 overflow-x-auto rounded-lg bg-card p-0.5" role="tablist" aria-label="Repo sections">
    {#each pages as page (page.id)}
      {@const badge = badges[page.id]}
      <a
        role="tab"
        href={href(page.id)}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-md px-[11px] py-1 text-[13px] font-medium text-fg-3 no-underline hover:text-fg aria-selected:bg-surface aria-selected:text-fg aria-selected:shadow-[0_0_0_1px_var(--color-border)]"
        aria-selected={current === page.id}
        data-testid="repo-tab-{page.id}"
      >
        {page.label}
        {#if badge}<span class="text-[11px] {badgeTone[badge.tone]}">{badge.text}</span>{/if}
      </a>
    {/each}
  </div>
</nav>
