<script lang="ts">
  import type { RepoLinks } from "./repoLinks";

  interface Props {
    name: keyof RepoLinks;
    href: string;
    text: string;
  }

  const { name, href, text }: Props = $props();
</script>

<a {href} class="text-[12.5px] text-fg-2 hover:text-fg hover:underline" data-testid="overview-repo-{name}">
  {text} <span aria-hidden="true">→</span>
</a>
