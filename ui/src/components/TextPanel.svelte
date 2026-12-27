<script lang="ts">
  import { fontFamily, FONTS, options } from "../lib/options.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const fonts = Object.entries(FONTS) as [keyof typeof FONTS, { label: string }][];
</script>

<aside aria-label="Text options">
  <header>
    <h2>Text</h2>
    <button class="icon" onclick={onclose} title="Close"><Icon name="close" /></button>
  </header>

  <fieldset class="directions">
    <legend>Direction</legend>
    <label><input type="radio" name="direction" bind:group={options.isVertical} value={false} />Horizontal</label>
    <label><input type="radio" name="direction" bind:group={options.isVertical} value={true} />Vertical</label>
  </fieldset>

  <fieldset class="fonts">
    <legend>Font</legend>
    {#each fonts as [font, { label }] (font)}
      <label>
        <input type="radio" name="font" bind:group={options.font} value={font} />
        {label}
        <span lang="ja" style:font-family={fontFamily(font)}>永遠に</span>
      </label>
    {/each}
    {#if options.font === "custom"}
      <input
        type="text"
        bind:value={options.customFont}
        placeholder="Name of an installed font"
        aria-label="Name of an installed font"
      />
    {/if}
  </fieldset>

  <label class="slider">
    <span>Size</span>
    <output>{options.size}</output>
    <input type="range" min="14" max="56" bind:value={options.size} />
  </label>
  <label class="slider">
    <span>Line spacing</span>
    <output>{options.leading.toFixed(1)}</output>
    <input type="range" min="1.2" max="2.6" step="0.1" bind:value={options.leading} />
  </label>
  <label class="slider">
    <span>Line length</span>
    <output>{options.length} characters</output>
    <input type="range" min="16" max="60" bind:value={options.length} />
  </label>

  <label class="check">
    <input type="checkbox" bind:checked={options.hasPictures} />
    <span>Pictures<small>Shows the game beside each text.</small></span>
  </label>
  <label class="check">
    <input type="checkbox" bind:checked={options.isJoined} />
    <span>Join lines<small>Leaves out the line breaks of the game.</small></span>
  </label>
  <label class="check">
    <input type="checkbox" bind:checked={options.isFocused} />
    <span>Focus on one text<small>Dims all others while you point at it.</small></span>
  </label>
</aside>

<style>
  aside {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2rem;
    width: 21rem;
    padding: 1.25rem 1.5rem 2rem;
    overflow-y: auto;
    background: var(--panel);
    user-select: none;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0 -0.5rem -0.75rem 0;
  }

  h2 {
    margin: 0;
    font-size: 1.25rem;
    font-weight: 600;
  }

  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: 0.4rem;
    padding: 0;
    color: var(--muted);
    font-size: 0.9375rem;
  }

  fieldset label {
    border-radius: 0.5rem;
    cursor: pointer;
  }

  fieldset label:has(:checked) {
    background: var(--selected);
    color: #fff;
  }

  fieldset label:not(:has(:checked)):hover {
    background: var(--raised);
  }

  fieldset label:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  [type="radio"] {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .directions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.25rem;
  }

  .directions label {
    padding: 0.4rem;
    text-align: center;
  }

  .fonts label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.5rem 0.9rem;
  }

  .fonts span {
    font-size: 1.25rem;
  }

  .fonts input[type="text"] {
    background: var(--raised);
    width: 100%;
    margin-top: 0.5rem;
  }

  .slider {
    display: grid;
    grid-template-columns: 1fr auto;
    row-gap: 0.3rem;
  }

  .slider span {
    color: var(--muted);
    font-size: 0.9375rem;
  }

  output {
    font-variant-numeric: tabular-nums;
  }

  .slider input {
    grid-column: 1 / -1;
    width: 100%;
    margin: 0;
  }

  .check {
    display: flex;
    gap: 0.6rem;
    align-items: baseline;
    cursor: pointer;
  }

  small {
    display: block;
    color: var(--muted);
    font-size: 0.9375rem;
  }

  @media (max-width: 48rem) {
    aside {
      position: fixed;
      inset: auto 0 0;
      z-index: 2;
      width: auto;
      max-height: 55vh;
      box-shadow: 0 -8px 28px rgb(0 0 0 / 0.45);
    }
  }
</style>
