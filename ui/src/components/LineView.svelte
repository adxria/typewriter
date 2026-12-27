<script lang="ts">
  import { untrack } from "svelte";
  import { app, labelOf, type Line } from "../lib/app.svelte";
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

  const clock = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });
  const full = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

  const rows = $derived(split(line.text, needle));
  const plain = $derived(options.isJoined ? joinLines(line.text) : line.text);

  let isEditing = $state(false);
  let isCopied = $state(false);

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

  const items = (): Item[] => [
    { label: "Copy", run: copy },
    ...app.settings.links.map(({ name, url }) => ({
      label: name,
      href: url.replaceAll("{text}", () => encodeURIComponent(plain)),
    })),
    { label: "Edit", run: () => (isEditing = true) },
    { label: "Delete", run: () => app.remove([line.id]) },
  ];

  function editor(input: HTMLTextAreaElement) {
    input.value = untrack(() => line.text);
    input.focus();
    let isDone = false;
    const finish = async (isSaved: boolean) => {
      if (isDone) return;
      isDone = true;
      const text = input.value.trim();
      if (isSaved && !text) app.remove([line.id]);
      if (isSaved && text && text !== line.text) {
        const error = await app.send("PUT", `/api/lines/${line.id}`, { text });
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
    // Browsers also report that a removed field has lost the focus.
    return () => (input.onblur = null);
  }
</script>

<!-- Line breaks are only visible and not part of the text, so that a dictionary
     also finds words that continue on the next row. -->
<article data-id={line.id} class={{ target: isTarget, dimmed: isDimmed }}>
  <time>{clock.format(line.time)}</time>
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
    {#if onopen}
      <button class="icon" title="Show in its place" onclick={onopen}><Icon name="open" /></button>
    {:else}
      <button class="icon" title={isCopied ? "Copied" : "Copy"} onclick={copy}><Icon name={isCopied ? "done" : "copy"} /></button>
    {/if}
    <Menu {items} info={[full.format(line.time), labelOf(line)].filter(Boolean).join(", ")} />
  </div>
</article>

<style>
  article {
    display: grid;
    grid-template-columns: var(--row);
    justify-content: center;
    /* Much more than between two rows, so that every text stands by itself. */
    padding-block: calc(var(--text-size) * 1.1);
    transition: opacity 0.15s;
  }

  /* With the pointer outside the page, the user may be scrolling with the keys. */
  :global(html:hover) .dimmed {
    opacity: 0.42;
  }

  time,
  .buttons {
    height: calc(var(--text-size) * var(--text-height));
    user-select: none;
  }

  /* The time shows where a text starts. The buttons wait for the user to point at
     it. */
  article:not(:hover, :has(:focus-visible, :global([aria-expanded="true"]))) {
    time {
      opacity: 0.65;
    }

    .buttons {
      opacity: 0;
    }
  }

  time {
    display: flex;
    align-items: center;
    overflow: hidden;
    color: var(--muted);
    font-size: 0.875rem;
    white-space: nowrap;
  }

  .buttons {
    display: flex;
    align-items: center;
    justify-content: flex-end;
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
    color: var(--reading);
    font-family: var(--text-font);
    font-size: var(--text-size);
    line-height: var(--text-height);
    letter-spacing: 0.02em;
    overflow-wrap: anywhere;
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

  /* In vertical text, every line is a column with the time above and the buttons
     below. */
  :global(.vertical) article {
    height: 100%;
    padding-block: calc(var(--text-size) * 0.9);
  }

  :global(.vertical) .text {
    letter-spacing: 0.06em;
  }

  :global(.vertical) :is(time, .buttons) {
    width: auto;
    height: auto;
    justify-content: center;
    writing-mode: horizontal-tb;
  }

  :global(.vertical) time {
    overflow: visible;
  }

  :global(.vertical) .buttons {
    align-items: center;
  }
</style>
