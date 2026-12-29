<script lang="ts" module>
  const full = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { app, categoryOf, pictureOf, tabOf, type Line } from "../lib/app.svelte";
  import { options } from "../lib/options.svelte";
  import { joinLines, separator, split } from "../lib/text";
  import Icon from "./Icon.svelte";
  import Menu, { type Item } from "./Menu.svelte";

  interface Props {
    line: Line;
    /** Search text to highlight. */
    needle?: string;
    /** Shows the line in its category. */
    onopen?: () => void;
    /** Marks the line that the user was looking for. */
    isTarget?: boolean;
    /** The user is reading another line. */
    isDimmed?: boolean;
  }
  let { line, needle = "", onopen, isTarget = false, isDimmed = false }: Props = $props();

  const rows = $derived(split(line.text, needle));
  const plain = $derived(options.isJoined ? joinLines(line.text) : line.text);

  let isEditing = $state(false);
  let isCopied = $state(false);
  /** The line whose picture did not load. The page tries again with new data. */
  let failed = $state.raw<Line | null>(null);
  const hasPicture = $derived(options.hasPictures && line.picture && failed !== line);

  /** The space between two rows, which belongs to the text. */
  function gap(index: number): string {
    const texts = line.text.split("\n");
    return separator(texts[index - 1], texts[index]);
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(plain);
      isCopied = true;
      setTimeout(() => (isCopied = false), 1500);
    } catch {
      app.say("Could not copy the text");
    }
  }

  const category = $derived(categoryOf(line));
  const tab = $derived(tabOf(line));

  const items = (): Item[] => [
    { label: "Copy", run: copy },
    ...app.settings.links.map(({ name, url }) => ({
      label: name,
      href: url.replaceAll("{text}", () => encodeURIComponent(plain)),
    })),
    { label: "Edit", run: () => (isEditing = true) },
    ...(app.targets(category, tab).length
      ? [{ label: "Move to another tab", run: () => (app.moving = { ids: [line.id], category, tab }) }]
      : []),
    { label: "Delete", run: () => app.remove([line.id]) },
  ];

  /** When it was saved, and its tab if there are any. */
  function info() {
    const name = app.tabs(category).find(({ id }) => id === tab)?.name;
    return full.format(line.time) + (name ? `, ${name}` : "");
  }

  function editor(input: HTMLTextAreaElement) {
    const { id, text: before } = untrack(() => line);
    input.value = before;
    input.focus();
    let isDone = false;
    const finish = async (isSaved: boolean) => {
      if (isDone) return;
      isDone = true;
      const text = input.value.trim();
      if (isSaved && !text) app.remove([id]);
      if (isSaved && text && text !== before) {
        const error = await app.send("PUT", `/api/lines/${id}`, { text });
        if (error) {
          app.say(`Could not save: ${error}`);
          isDone = false;
          return;
        }
      }
      isEditing = false;
    };
    input.onblur = () => finish(true);
    input.onkeydown = (event) => {
      // Enter also confirms a word while typing Japanese.
      if (event.isComposing) return;
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        finish(true);
      } else if (event.key === "Escape") {
        event.stopPropagation();
        finish(false);
      }
    };
    return () => {
      // Only some browsers report that a removed field has lost the focus.
      input.onblur = null;
      queueMicrotask(() => finish(true));
    };
  }
</script>

<!-- Line breaks are only visible and not part of the text, so that a dictionary
     also finds words that continue on the next row. -->
<article data-id={line.id} class={{ target: isTarget, dimmed: isDimmed, pictured: hasPicture }}>
  {#if hasPicture}
    <button class="picture" title="Enlarge" onclick={() => (app.enlarged = line)}>
      <img src={pictureOf(line)} alt="" loading="lazy" decoding="async" draggable="false" onerror={() => (failed = line)} />
    </button>
  {/if}
  <div class="text" lang={app.settings.language === "ja" ? "ja" : undefined}>
    {#if isEditing}
      <textarea
        rows={rows.length}
        aria-label="Text"
        title="Enter saves, Shift+Enter starts a new row, Esc cancels"
        {@attach editor}
      ></textarea>
    {:else}
      {#each rows as row, index}{#if index}{gap(index)}<span class="break"></span>{/if}{#each row as piece}{#if piece.isHit}<mark>{piece.text}</mark>{:else}{piece.text}{/if}{/each}{/each}
    {/if}
  </div>
  <div class="buttons">
    {#if line.sound}
      {const isPlaying = $derived(app.playing === line.id)}
      <button class="icon play" title={isPlaying ? "Stop" : "Play the sound"} onclick={() => app.play(line)}>
        <Icon name={isPlaying ? "stop" : "play"} />
      </button>
    {/if}
    {#if onopen}
      <button class="icon" title="Show in its place" onclick={onopen}><Icon name="open" /></button>
    {:else}
      <button class="icon" title={isCopied ? "Copied" : "Copy"} onclick={copy}><Icon name={isCopied ? "done" : "copy"} /></button>
    {/if}
    <Menu {items} {info} />
  </div>
</article>

<style>
  article {
    display: grid;
    grid-template-columns: var(--row);
    justify-content: center;
    /* Much more than between two rows, so that every text stands by itself. */
    padding-block: calc(var(--text-size) * 1.1);
  }

  /* The page only fades and never moves anything, so this also suits people who
     turned animations off in Windows. */
  .text,
  .buttons {
    transition: opacity 0.18s ease-out;
  }

  /* With the pointer outside the page, the user may be scrolling with the keys.
     Pictures stay bright, to find a scene again. */
  :global(html:hover) .dimmed :is(.text, .buttons) {
    opacity: 0.42;
    transition-duration: 0.35s;
  }

  .buttons {
    grid-column: 3;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    height: calc(var(--text-size) * var(--text-height));
    user-select: none;
  }

  .buttons > :global(*) {
    transition: opacity 0.2s;
  }

  /* Only the text and its sound are there until the user points at it. */
  article:not(:hover, :has(:focus-visible, :global([aria-expanded="true"]))) .buttons > :global(:not(.play)) {
    opacity: 0;
  }

  .buttons :global(.icon) {
    width: 2.5rem;
    height: 2.5rem;
    color: var(--muted);
  }

  .buttons :global(.icon):is(:hover, :global([aria-expanded="true"])) {
    color: var(--ink);
  }

  .text {
    grid-column: 2;
    color: var(--reading);
    font-family: var(--text-font);
    font-size: var(--text-size);
    line-height: var(--text-height);
    letter-spacing: 0.02em;
    overflow-wrap: anywhere;
  }

  /* It always has the same size, so that nothing moves when it has loaded. */
  .picture {
    grid-column: 1;
    align-self: start;
    width: var(--picture);
    aspect-ratio: 16 / 9;
    cursor: zoom-in;
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: 0.4rem;
    object-fit: contain;
    user-select: none;
  }

  .pictured {
    padding-block: 0.75rem;
  }

  .pictured :is(.text, .buttons) {
    align-self: center;
  }

  /* There is no space beside the text. */
  @media (max-width: 52rem) {
    :global(main:not(.vertical)) .picture {
      grid-column: 2;
      margin-bottom: 0.6rem;
    }

    :global(main:not(.vertical)) .pictured :is(.text, .buttons) {
      grid-row: 2;
    }
  }

  .break::after {
    content: "\a";
    white-space: pre;
  }

  :global(.joined) .break::after {
    content: none;
  }

  mark {
    border-radius: 0.1em;
    background: var(--found);
    color: inherit;
  }

  textarea {
    display: block;
    field-sizing: content;
    inline-size: calc(100% + 1.8rem);
    margin-inline: -0.9rem;
    padding-block: 0;
    line-height: inherit;
    letter-spacing: inherit;
    resize: none;
  }

  .target .text {
    animation: found 2.5s ease-out;
  }

  @keyframes found {
    from {
      background-color: var(--found);
    }
  }

  /* In vertical text, every line is a column with the buttons below. */
  :global(.vertical) article {
    height: 100%;
    padding-block: calc(var(--text-size) * 0.9);
  }

  :global(.vertical) .pictured {
    padding-block: 0.5rem;
  }

  :global(.vertical) .picture {
    align-self: center;
  }

  :global(.vertical) .text {
    letter-spacing: 0.06em;
  }

  :global(.vertical) .buttons {
    flex-wrap: wrap;
    align-content: start;
    align-self: center;
    justify-content: center;
    width: 5rem;
    height: auto;
    writing-mode: horizontal-tb;
  }

  /* The other buttons are in the next row. */
  :global(.vertical) .play {
    margin-inline: 1.25rem;
  }
</style>
