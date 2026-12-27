<script lang="ts">
  import { app, modAddressOf } from "../lib/app.svelte";
  import { countTexts } from "../lib/text";
  import Icon from "./Icon.svelte";

  let { category }: { category: string } = $props();

  const stuck = $derived(app.stuck(category));
  const text = $derived.by(() => {
    if (stuck.length > 1) return `The mod no longer uses ${stuck.length} tabs that still have texts.`;
    const [{ id, name }] = stuck;
    return `The mod no longer uses the tab “${name}”. It still has ${countTexts(app.linesIn(category, id).length)}.`;
  });
</script>

{#if stuck.length}
  <p role="status">
    <span>{text}</span>
    <a href={modAddressOf(category)}>Review</a>
    <button class="icon" onclick={() => app.ignoreStuck(category)} title="Leave them there"><Icon name="close" /></button>
  </p>
{/if}

<style>
  p {
    display: flex;
    flex: none;
    gap: 1rem;
    align-items: center;
    justify-content: center;
    margin: 0 1.5rem 0.5rem;
    color: var(--problem);
  }

  a {
    color: var(--ink);
    text-underline-offset: 0.2em;
  }
</style>
