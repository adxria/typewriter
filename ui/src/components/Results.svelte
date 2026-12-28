<script lang="ts">
  import { app, categoryOf, contains, nameOf, type Line } from "../lib/app.svelte";
  import { options } from "../lib/options.svelte";
  import { searchable } from "../lib/text";
  import LineView from "./LineView.svelte";

  interface Props {
    query: string;
    /** Only search here, or everywhere if this is null. */
    category: string | null;
    onopen: (line: Line) => void;
  }
  let { query, category, onopen }: Props = $props();

  const CHUNK = 100;

  const day = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });

  const needle = $derived(searchable(query));
  const results = $derived.by(() => {
    if (!needle) return [];
    const lines = category === null ? app.lines : (app.categories.get(category) ?? []);
    return lines.filter((line) => contains(line, needle)).reverse();
  });

  const hasPictures = $derived(options.hasPictures && results.some(({ picture }) => picture));
  const hasSounds = $derived(results.some(({ sound }) => sound));

  let limit = $state(CHUNK);
  let view: HTMLElement;
  $effect(() => {
    needle;
    category;
    limit = CHUNK;
    view.scrollTop = 0;
  });

  const groupOf = (line: Line) =>
    category === null ? `${nameOf(categoryOf(line))}, ${day.format(line.time)}` : day.format(line.time);
</script>

<main bind:this={view} class={{ joined: options.isJoined, pictures: hasPictures, sounds: hasSounds }}>
  <div class="column">
    {#if needle}
      <p class="row" role="status">
        <span>{results.length ? `${results.length} ${results.length === 1 ? "text" : "texts"}, newest first` : `No text contains “${query.trim()}”.`}</span>
      </p>
    {/if}
    {#each results.slice(0, limit) as line, index (line.id)}
      {#if !index || groupOf(results[index - 1]) !== groupOf(line)}<h2 class="row"><span>{groupOf(line)}</span></h2>{/if}
      <LineView {line} {needle} onopen={() => onopen(line)} />
    {/each}
    {#if results.length > limit}
      <button class="button" onclick={() => (limit += CHUNK)}>Show more</button>
    {/if}
  </div>
</main>

<style>
  .column {
    padding: 1.5rem 1.5rem 45vh;
  }

  p {
    color: var(--muted);
  }

  h2 {
    padding-block: 2.5rem 1rem;
    color: var(--soft);
  }

  .button {
    display: block;
    margin: 1rem auto;
  }
</style>
