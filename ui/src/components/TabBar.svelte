<script lang="ts">
  import { ALL, app, tabOf, type Tab } from "../lib/app.svelte";

  let { category, tabs }: { category: string; tabs: Tab[] } = $props();

  const unread = $derived(new Set(app.unread(category).map(tabOf)));

  /** With many tabs in a narrow window, the current one must not be hidden.
   * The row may still get its width, so this is done again when it changes. */
  function reveal(button: HTMLElement) {
    const observer = new ResizeObserver(() => button.scrollIntoView({ block: "nearest", inline: "center" }));
    observer.observe(button.parentElement!);
    return () => observer.disconnect();
  }
</script>

<!-- The keys are shown on both sides, as in a game, so that they can be found. -->
{#snippet key(letter: string, step: number, label: string)}
  <button class="key" onclick={() => app.turnTab(step)} title="{label} ({letter})" aria-label={label} aria-keyshortcuts={letter}>
    <kbd>{letter}</kbd>
  </button>
{/snippet}

<nav aria-label="Tabs">
  {@render key("A", -1, "Previous tab")}
  <div class="list">
    {#each tabs as { id, name, isOld } (id)}
      <button aria-current={id === app.tab ? "true" : undefined} onclick={() => app.showTab(category, id)} {@attach id === app.tab && reveal}>
        {name}{#if isOld}{" "}<small>old</small>{/if}
        {#if id !== ALL && unread.has(id)}<span class="dot" role="img" aria-label="New text"></span>{/if}
      </button>
    {/each}
  </div>
  {@render key("D", 1, "Next tab")}
</nav>

<style>
  nav {
    display: flex;
    gap: 0.5rem;
    justify-content: center;
    align-items: center;
    min-width: 0;
    user-select: none;
  }

  /* Only the tabs scroll, so that both keys stay in sight. */
  .list {
    display: flex;
    gap: 0.25rem;
    min-width: 0;
    overflow: auto hidden;
    scrollbar-width: none;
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

  .list button:focus-visible {
    outline-offset: -2px;
  }

  /* The button is larger than the key in it, so that it is easy to hit. */
  .key {
    padding: 0.4rem 0.25rem;
    color: var(--muted);
  }

  kbd {
    display: block;
    width: 1.375rem;
    border: 1px solid var(--muted);
    border-radius: 0.25rem;
    font: 600 0.75rem/1.25rem "Segoe UI", system-ui, sans-serif;
    text-align: center;
  }

  .key:hover kbd {
    border-color: var(--ink);
  }

  /* A phone has no keys to press, and the tabs need the space. */
  @media (max-width: 40rem), (pointer: coarse) {
    .key {
      display: none;
    }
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
