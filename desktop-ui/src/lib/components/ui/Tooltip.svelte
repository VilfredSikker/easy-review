<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    text: string;
    children: Snippet<[string]>;
  }

  const { text, children }: Props = $props();
  const id = $props.id();
</script>

<span class="tip-host">
  {@render children(id)}
  <span {id} role="tooltip" class="tip">{text}</span>
</span>

<style>
  .tip-host {
    position: relative;
    display: inline-flex;
  }
  .tip {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: 50;
    width: max-content;
    max-width: min(360px, 60vw);
    padding: 4px 8px;
    border: 1px solid var(--color-border);
    border-radius: 6px;
    background: var(--color-card);
    color: var(--color-fg-2);
    font-size: 11.5px;
    font-weight: 400;
    line-height: 1.35;
    overflow-wrap: anywhere;
    white-space: normal;
    box-shadow: 0 6px 18px color-mix(in srgb, var(--color-ground) 45%, transparent);
    pointer-events: none;
    opacity: 0;
    visibility: hidden;
    transition:
      opacity 80ms ease,
      visibility 0s linear 80ms;
  }
  .tip-host:hover > .tip {
    opacity: 1;
    visibility: visible;
    transition:
      opacity 80ms ease 150ms,
      visibility 0s linear 150ms;
  }
  .tip-host:active > .tip {
    opacity: 0;
    visibility: hidden;
    transition: none;
  }
</style>
