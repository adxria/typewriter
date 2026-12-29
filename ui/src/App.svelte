<script lang="ts">
  import { addressOf, app, modAddressOf, nameOf } from "./lib/app.svelte";
  import { fontFamily, options, saveOptions } from "./lib/options.svelte";
  import Home from "./components/Home.svelte";
  import Icon from "./components/Icon.svelte";
  import Logo from "./components/Logo.svelte";
  import ModPage from "./components/ModPage.svelte";
  import MoveDialog from "./components/MoveDialog.svelte";
  import PictureDialog from "./components/PictureDialog.svelte";
  import Reader from "./components/Reader.svelte";
  import Results from "./components/Results.svelte";
  import SettingsPage from "./components/SettingsPage.svelte";
  import StuckTabs from "./components/StuckTabs.svelte";
  import TabBar from "./components/TabBar.svelte";
  import TextPanel from "./components/TextPanel.svelte";

  /** The padding of the header and the space around the tabs, in pixels. */
  const SPACE = 120;

  let isEverywhere = $state(false);
  let query = $state("");
  let isTextOpen = $state(false);

  const category = $derived(app.category);
  const title = $derived.by(() => {
    if (app.isInSettings) return "Settings";
    if (app.mod !== null) return `Mod for ${app.mod}`;
    return category === null ? "" : nameOf(category);
  });
  /** The other pages have no keys, and only the tool that closes them. */
  const isForReading = $derived(!app.isInSettings && app.mod === null);
  /** The game of the texts or of the mod that is shown. */
  const game = $derived(app.mod ?? category);
  const tabs = $derived(category === null ? [] : app.tabs(category));

  const hasTabs = $derived(tabs.length > 0 && !app.isSearching);
  let header: HTMLElement;
  let width = $state(0);
  /** The tabs have their own row if there is no space beside the title. */
  let isStacked = $state(false);

  $effect(() => {
    tabs;
    title;
    width;
    if (!hasTabs) return;
    const list = header.querySelector("nav .list")!;
    const name = header.querySelector(".back span")!;
    const size = (element: Element) => element.getBoundingClientRect().width;
    // All of this is the same in both layouts, so they cannot alternate.
    const start = size(header.querySelector(".start")!) - name.clientWidth + name.scrollWidth;
    // The keys beside the tabs need space too.
    const keys = [...header.querySelectorAll("nav .key")].reduce((sum, key) => sum + size(key), 0);
    const tabsWidth = keys + list.lastElementChild!.getBoundingClientRect().right - list.firstElementChild!.getBoundingClientRect().left;
    isStacked = start + tabsWidth + size(header.querySelector(".tools")!) + SPACE > width;
  });

  $effect(saveOptions);

  app.start();

  function openSearch() {
    if (!app.isSearching) query = "";
    app.isSearching = true;
  }

  function closeSearch() {
    app.isSearching = false;
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && !event.isComposing && app.isSearching) {
      // It may only be meant for the menu or the picture of a result.
      if (!document.querySelector(":popover-open, dialog[open]")) closeSearch();
      return;
    }
    if (event.ctrlKey || event.altKey || event.metaKey || event.isComposing || !isForReading) return;
    if ((event.target as HTMLElement).closest("input, textarea, select, dialog, [popover]")) return;
    if (event.key === "/") {
      event.preventDefault();
      openSearch();
    } else if (!app.isSearching && !event.shiftKey && !event.repeat) {
      // The place on the keyboard counts, whatever language it is set to.
      if (event.code === "KeyA") app.turnTab(-1);
      else if (event.code === "KeyD") app.turnTab(1);
    }
  }
</script>

<svelte:head><title>{title || "typewriter"}</title></svelte:head>
<svelte:window {onkeydown} />

{#snippet back()}<Icon name="back" /><span>{title}</span>{/snippet}

<header bind:this={header} bind:clientWidth={width} class={{ tabbed: hasTabs, stacked: hasTabs && isStacked }}>
  <div class="start">
    <a class="logo" href="#home" aria-label="typewriter, all categories"><Logo /></a>
    {#if title && !app.isSearching}
      <h1>
        {#if app.isInSettings}
          <button class="back" onclick={() => app.closeSettings()} title="Back">{@render back()}</button>
        {:else if app.mod !== null}
          <a class="back" href={addressOf(app.mod)} title="Back to the texts">{@render back()}</a>
        {:else}
          <a class="back" href="#home" title="All categories">{@render back()}</a>
        {/if}
      </h1>
    {/if}
  </div>
  {#if app.isSearching}
    <!-- svelte-ignore a11y_autofocus -->
    <input type="search" placeholder="Search your texts" aria-label="Search your texts" autofocus bind:value={query} />
    {#if category !== null}
      <label><input type="checkbox" bind:checked={isEverywhere} /> All categories</label>
    {/if}
    <button class="icon" onclick={closeSearch} title="Close the search"><Icon name="close" /></button>
  {:else}
    {#if category !== null && hasTabs}<TabBar {category} {tabs} />{/if}
    <!-- The button that opened a page stays in its place and closes it. -->
    <div class={["tools", { away: !isForReading }]}>
      <button class="icon" onclick={openSearch} title="Search (/)"><Icon name="search" /></button>
      {#if game !== null && app.mods[game]}
        {#if app.mod === null}
          <a class="icon" href={modAddressOf(game)} title="Mod for this game"><Icon name="mod" /></a>
        {:else}
          <a class="icon stays" href={addressOf(game)} title="Close"><Icon name="close" /></a>
        {/if}
      {/if}
      <button class="icon" onclick={() => (isTextOpen = !isTextOpen)} aria-expanded={isTextOpen} title="Text options">
        <Icon name="text" />
      </button>
      {#if app.isInSettings}
        <button class="icon stays" onclick={() => app.closeSettings()} title="Close"><Icon name="close" /></button>
      {:else}
        <button class="icon" onclick={() => app.openSettings()} title="Settings"><Icon name="settings" /></button>
      {/if}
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
      {#if app.isSearching}
        <Results {query} category={isEverywhere ? null : category} onopen={(line) => app.open(line)} />
      {:else if app.isInSettings}
        {#if app.settings.port}<SettingsPage />{/if}
      {:else if app.mod !== null}
        <ModPage game={app.mod} />
      {:else if category === null}
        <Home />
      {:else}
        <StuckTabs {category} />
        {#key `${category}\n${app.tab}`}<Reader {category} tab={app.tab} />{/key}
      {/if}
    {/if}
  </div>
  {#if isTextOpen && isForReading}<TextPanel onclose={() => (isTextOpen = false)} />{/if}
</div>

{#if app.enlarged}<PictureDialog line={app.enlarged} />{/if}
{#if app.moving}<MoveDialog {...app.moving} />{/if}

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

  /* The tabs are in the middle of the window, unless a long title needs the space. */
  .tabbed {
    display: grid;
    grid-template-columns: minmax(max-content, 1fr) auto minmax(max-content, 1fr);
  }

  .stacked {
    grid-template-rows: 5rem auto;
    grid-template-columns: minmax(0, 1fr) auto;
    row-gap: 0;
    height: auto;
  }

  .stacked > :global(nav) {
    grid-row: 2;
    grid-column: 1 / -1;
    padding-bottom: 0.75rem;
  }

  .start {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    justify-self: start;
    min-width: 0;
    max-width: 100%;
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

  /* Hidden buttons still take their space, so the others do not move. */
  .away > :not(.stays) {
    visibility: hidden;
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
