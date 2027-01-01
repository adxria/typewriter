<script lang="ts">
  import { addressOf, app, nameOf, NO_SHORTCUT, UNCATEGORIZED } from "../lib/app.svelte";
  import { countTexts } from "../lib/text";

  const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

  /** The category for grabbed text, if it goes to the page. */
  const grabbed = $derived(app.canGrab && app.settings.output !== "clipboard" ? app.settings.category : null);

  const cards = $derived.by(() => {
    const names = new Set([...app.categories.keys(), ...Object.keys(app.mods)]);
    // This one may not have any text yet.
    if (grabbed !== null && app.lines.length) names.add(grabbed);
    return [...names]
      .map((category) => {
        const lines = app.categories.get(category) ?? [];
        return {
          category,
          count: lines.length,
          unread: app.unread(category).length,
          last: lines.at(-1)?.time ?? 0,
        };
      })
      .sort((a, b) => b.last - a.last);
  });

  const emptyText = $derived.by(() => {
    const { shortcut, output } = app.settings;
    if (!app.canGrab) return "Text appears here when you play a game with a mod for typewriter.";
    if (output === "clipboard") return "Grabbed text goes to the clipboard only. You can change that in the settings.";
    if (shortcut === NO_SHORTCUT) return "The shortcut is turned off in the settings.";
    return `Press ${shortcut} in a game and drag a box over some text. It appears here.`;
  });
</script>

<main>
  {#if cards.length}
    <nav aria-label="Categories">
      {#each cards as { category, count, unread, last } (category)}
        <a href={addressOf(category)}>
          <!-- Without a picture, the name is on a plain cover. -->
          <div class={{ cover: true, plain: category === UNCATEGORIZED }} aria-hidden="true">
            {nameOf(category)}
            {#if category !== UNCATEGORIZED}
              <img
                src="/api/cover?game={encodeURIComponent(category)}"
                alt=""
                hidden
                onload={(event) => ((event.currentTarget as HTMLImageElement).hidden = false)}
              />
            {/if}
          </div>
          <strong>{nameOf(category)}</strong>
          <span class="facts">
            <span>{countTexts(count)}</span>
            {#if unread}<span class="new">{unread} new</span>{/if}
          </span>
          {#if last}<span class="facts">{day.format(last)}</span>{/if}
          {#if category === grabbed}
            <span class="facts">Grabbed text goes here</span>
          {/if}
        </a>
      {/each}
    </nav>
  {:else}
    <div class="empty">
      <h1>Nothing here yet</h1>
      <p>{emptyText}</p>
    </div>
  {/if}
</main>

<style>
  nav {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
    gap: 3rem 2rem;
    max-width: 72rem;
    margin: 0 auto;
    padding: 2.5rem 1.5rem 4rem;
  }

  a {
    display: flex;
    flex-direction: column;
    min-width: 0;
    color: inherit;
    text-decoration: none;
  }

  .cover {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 2 / 3;
    margin-bottom: 1rem;
    padding: 0.75rem;
    overflow: hidden;
    border-radius: 0.6rem;
    background: var(--raised);
    font-size: 1.25rem;
    font-weight: 600;
    line-height: 1.25;
    text-align: center;
    overflow-wrap: anywhere;
  }

  .plain {
    background: var(--panel);
    color: var(--muted);
  }

  img {
    position: absolute;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  a:hover .cover {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
  }

  strong {
    overflow: hidden;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .facts {
    display: flex;
    gap: 0.75rem;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .new {
    color: var(--new);
    font-weight: 600;
  }

  .empty {
    max-width: 30rem;
    margin: 28vh auto 0;
    padding: 0 1.5rem;
    text-align: center;
  }

  h1 {
    margin: 0 0 0.5rem;
    font-size: 1.5rem;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--soft);
    text-wrap: balance;
  }
</style>
