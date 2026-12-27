<script lang="ts">
  import { app, nameOf, type Line } from "./lib/app.svelte";
  import { fontFamily, options, saveOptions } from "./lib/options.svelte";
  import Home from "./components/Home.svelte";
  import Icon from "./components/Icon.svelte";
  import Logo from "./components/Logo.svelte";
  import Reader from "./components/Reader.svelte";
  import Results from "./components/Results.svelte";
  import SettingsPage from "./components/SettingsPage.svelte";
  import TextPanel from "./components/TextPanel.svelte";

  let isSearching = $state(false);
  let isEverywhere = $state(false);
  let query = $state("");
  let isTextOpen = $state(false);

  const category = $derived(app.category);
  const title = $derived(app.isInSettings ? "Settings" : category === null ? "" : nameOf(category));
  const labels = $derived(category === null ? [] : app.labels(category));
  const isFiltered = $derived(labels.some((label) => app.hiddenLabels.has(label)));

  // Choosing something else ends the search.
  $effect(() => {
    category;
    app.isInSettings;
    closeSearch();
  });

  $effect(saveOptions);

  app.start();

  function openSearch() {
    isSearching = true;
  }

  function closeSearch() {
    isSearching = false;
    query = "";
  }

  function openResult(line: Line) {
    app.open(line);
    closeSearch();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && !event.isComposing && isSearching) {
      // It may only be meant for the menu of a result.
      if (!document.querySelector(":popover-open")) closeSearch();
      return;
    }
    if (event.key !== "/" || event.ctrlKey || event.altKey || event.metaKey || app.isInSettings) return;
    if ((event.target as HTMLElement).closest("input, textarea, select, dialog")) return;
    event.preventDefault();
    openSearch();
  }
</script>

<svelte:head><title>{title || "typewriter"}</title></svelte:head>
<svelte:window {onkeydown} />

<header>
  <a class="logo" href="#home" aria-label="typewriter, all categories"><Logo /></a>
  {#if isSearching}
    <!-- svelte-ignore a11y_autofocus -->
    <input type="search" placeholder="Search your texts" aria-label="Search your texts" autofocus bind:value={query} />
    {#if category !== null}
      <label><input type="checkbox" bind:checked={isEverywhere} /> All categories</label>
    {/if}
    <button class="icon" onclick={closeSearch} title="Close the search"><Icon name="close" /></button>
  {:else if app.isInSettings}
    <h1>
      <button class="back" onclick={() => app.closeSettings()} title="Back"><Icon name="back" /><span>{title}</span></button>
    </h1>
  {:else}
    {#if category !== null}
      <h1>
        <a class="back" href="#home" title="All categories"><Icon name="back" /><span>{title}</span></a>
      </h1>
    {/if}
    <div class="tools">
      <button class="icon" onclick={openSearch} title="Search (/)"><Icon name="search" /></button>
      {#if labels.length}
        <button
          class={{ icon: true, active: isFiltered }}
          popovertarget="filter"
          title={isFiltered ? "Filter: some text is hidden" : "Filter"}
        >
          <Icon name="filter" />
        </button>
        <div id="filter" popover>
          {#each labels as label (label)}
            <label>
              <input
                type="checkbox"
                checked={!app.hiddenLabels.has(label)}
                onchange={(event) => app.showLabel(label, event.currentTarget.checked)}
              />
              {label || "No label"}
            </label>
          {/each}
        </div>
      {/if}
      <button class="icon" onclick={() => (isTextOpen = !isTextOpen)} aria-expanded={isTextOpen} title="Text options">
        <Icon name="text" />
      </button>
      <button class="icon" onclick={() => app.openSettings()} title="Settings"><Icon name="settings" /></button>
    </div>
  {/if}
</header>

{#if app.notice}
  <p class="notice" role="status">{app.notice}</p>
{:else if app.mistake}
  <p class="notice" role="status">Could not read the settings: {app.mistake}</p>
{/if}

<div class="body">
  <div
    class="view"
    style:--text-font={fontFamily()}
    style:--text-size="{options.size}px"
    style:--text-length={options.length}
    style:--text-height={options.leading + (options.isVertical ? 0.4 : 0)}
  >
    {#if app.isLoaded}
      {#if isSearching}
        <Results {query} category={isEverywhere ? null : category} onopen={openResult} />
      {:else if app.isInSettings}
        {#if app.settings.port}<SettingsPage />{/if}
      {:else if category === null}
        <Home />
      {:else}
        {#key category}<Reader {category} />{/key}
      {/if}
    {/if}
  </div>
  {#if isTextOpen && !app.isInSettings}<TextPanel onclose={() => (isTextOpen = false)} />{/if}
</div>

{#if app.message}
  {const { text, action } = $derived(app.message)}
  <div class="message" role="status">
    <span>{text}</span>
    {#if action}
      <button
        onclick={() => {
          const { run } = action;
          app.message = null;
          run();
        }}
      >
        {action.label}
      </button>
    {/if}
  </div>
{/if}

<style>
  header {
    display: flex;
    flex: none;
    gap: 0.5rem;
    align-items: center;
    height: 5rem;
    padding: 0 1.5rem 0 2rem;
    user-select: none;
  }

  .logo {
    flex: none;
    margin-right: 0.75rem;
  }

  h1 {
    min-width: 0;
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 600;
  }

  .back {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    max-width: 100%;
    height: 2.75rem;
    padding: 0 0.9rem 0 0.4rem;
    border-radius: 0.5rem;
    color: var(--soft);
    text-decoration: none;
  }

  .back:hover {
    background: var(--raised);
    color: var(--ink);
  }

  .back span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tools {
    display: flex;
    margin-left: auto;
  }

  .active {
    color: var(--new);
  }

  input[type="search"] {
    flex: 1;
    max-width: 34rem;
  }

  header > label {
    display: flex;
    flex: none;
    gap: 0.4rem;
    align-items: center;
    margin-left: 0.75rem;
    color: var(--soft);
  }

  header > .icon {
    margin-left: auto;
  }

  #filter {
    inset: 4.4rem 1.5rem auto auto;
    padding: 0.5rem;
  }

  #filter label {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    padding: 0.4rem 0.75rem 0.4rem 0.5rem;
    cursor: pointer;
  }

  .notice {
    flex: none;
    margin: 0;
    padding: 0.5rem 1.5rem;
    background: var(--raised);
  }

  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .view {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .message {
    position: fixed;
    bottom: 1.25rem;
    left: 50%;
    display: flex;
    gap: 1.25rem;
    align-items: center;
    max-width: 80vw;
    padding: 0.7rem 1.3rem;
    border-radius: 0.6rem;
    background: var(--ink);
    color: var(--ground);
    translate: -50%;
  }

  .message button {
    flex: none;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }

  @media (max-width: 40rem) {
    header {
      padding-inline: 1rem 0.5rem;
    }

    .logo {
      margin-right: 0;
    }

    header:has(input[type="search"]) .logo {
      display: none;
    }
  }
</style>
