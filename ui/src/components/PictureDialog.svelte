<script lang="ts">
  import { onMount } from "svelte";
  import { app, pictureOf, type Line } from "../lib/app.svelte";

  let { line }: { line: Line } = $props();

  let dialog: HTMLDialogElement;

  onMount(() => dialog.showModal());

  function onclose() {
    app.enlarged = null;
    // The keys for scrolling would not work on the small picture.
    document.querySelector("main")?.focus({ preventScroll: true });
  }
</script>

<!-- Esc closes it too. -->
<dialog bind:this={dialog} {onclose} aria-label="Picture">
  <button onclick={() => dialog.close()} title="Close"><img src={pictureOf(line)} alt={line.text} /></button>
</dialog>

<style>
  dialog {
    width: 100vw;
    max-width: none;
    height: 100vh;
    max-height: none;
    padding: 0;
    border: 0;
    background: none;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.85);
  }

  button {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    cursor: zoom-out;
  }

  button:focus-visible {
    outline: none;
  }

  img {
    max-width: 94vw;
    max-height: 94vh;
    border-radius: 0.6rem;
  }
</style>
