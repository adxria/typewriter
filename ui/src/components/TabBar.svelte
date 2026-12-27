<script lang="ts">
  import { ALL, app, type Tab } from "../lib/app.svelte";

  let { category, tabs }: { category: string; tabs: Tab[] } = $props();

  const unread = $derived(new Set(app.unread(category).map(({ tab }) => tab ?? "")));

  /** With many tabs in a narrow window, the current one must not be hidden. */
  const reveal = (button: HTMLElement) => button.scrollIntoView({ block: "nearest", inline: "center" });
</script>

<nav aria-label="Tabs" title="A and D switch between the tabs">
  {#each tabs as { id, name, isOld } (id)}
    <button aria-current={id === app.tab ? "true" : undefined} onclick={() => app.showTab(category, id)} {@attach id === app.tab && reveal}>
      {name}{#if isOld}{" "}<small>old</small>{/if}
      {#if id !== ALL && unread.has(id)}<span class="dot" role="img" aria-label="New text"></span>{/if}
    </button>
  {/each}
</nav>

<style>
  nav {
    display: flex;
    gap: 0.25rem;
    justify-content: safe center;
    min-width: 0;
    overflow: auto hidden;
    scrollbar-width: none;
    user-select: none;
  }

  button {
    position: relative;
    flex: none;
    padding: 0.4rem 1.1rem;
    border-radius: 0.5rem;
    color: var(--soft);
    white-space: nowrap;
  }

  button:hover {
    color: var(--ink);
  }

  button[aria-current] {
    background: var(--selected);
    color: #fff;
  }

  button:focus-visible {
    outline-offset: -2px;
  }

  small {
    margin-left: 0.4rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .dot {
    position: absolute;
    top: 0.5rem;
    right: 0.5rem;
    width: 0.375rem;
    height: 0.375rem;
    border-radius: 50%;
    background: var(--new);
  }
</style>
