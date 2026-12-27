<script lang="ts">
  import { untrack } from "svelte";
  import { app, type Moving } from "../lib/app.svelte";
  import { cleanName } from "../lib/text";
  import Dialog from "./Dialog.svelte";

  let { ids, category, tab }: Moving = $props();

  const targets = $derived(tab === undefined ? [] : app.targets(category, tab));
  let name = $state("");
  let target = $state(untrack(() => targets[0]?.id ?? ""));

  function start(input: HTMLInputElement) {
    name = category;
    // The dialog has to open first.
    queueMicrotask(() => input.select());
  }

  function close(value: string) {
    if (value === "save") {
      if (tab !== undefined) app.moveToTab(ids, category, target, tab);
      else if (cleanName(name) !== category) app.move(ids, cleanName(name), category);
    }
    // This removes the dialog and what it was opened with.
    app.moving = null;
  }
</script>

{#if tab === undefined}
  <Dialog title="Move to a category" onclose={close}>
    <input list="names" placeholder="Uncategorized" aria-label="Category" autocomplete="off" bind:value={name} {@attach start} />
    <datalist id="names">
      {#each app.names as name}<option value={name}></option>{/each}
    </datalist>
  </Dialog>
{:else}
  <Dialog title="Move to a tab" onclose={close}>
    <div>
      {#each targets as { id, name } (id)}
        <label>
          <input type="radio" name="tab" value={id} bind:group={target} />
          {name}
        </label>
      {/each}
    </div>
  </Dialog>
{/if}

<style>
  div {
    display: grid;
    gap: 0.25rem;
  }

  label {
    padding: 0.55rem 0.9rem;
    border-radius: 0.5rem;
    color: var(--soft);
    cursor: pointer;
  }

  label:hover {
    background: var(--raised);
    color: var(--ink);
  }

  label:has(:checked) {
    background: var(--selected);
    color: #fff;
  }

  label:has(:focus-visible) {
    outline: 2px solid var(--accent);
  }

  input[type="radio"] {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
</style>
