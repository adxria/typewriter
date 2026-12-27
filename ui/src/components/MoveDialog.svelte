<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { app, type Moving } from "../lib/app.svelte";
  import { cleanName } from "../lib/text";

  let { ids, category, tab }: Moving = $props();

  const targets = $derived(tab === undefined ? [] : app.targets(category, tab));
  let name = $state(untrack(() => category));
  let target = $state(untrack(() => targets[0]?.id ?? ""));

  let dialog: HTMLDialogElement;
  let input = $state<HTMLInputElement>();

  onMount(() => {
    dialog.showModal();
    input?.select();
  });

  function onclose() {
    if (dialog.returnValue === "move") {
      if (tab !== undefined) app.moveToTab(ids, category, target, tab);
      else if (cleanName(name) !== category) app.move(ids, cleanName(name), category);
    }
    // This removes the dialog and what it was opened with.
    app.moving = null;
  }
</script>

<dialog bind:this={dialog} {onclose} aria-labelledby="move-title">
  <form method="dialog">
    <h2 id="move-title">{tab === undefined ? "Move to a category" : "Move to a tab"}</h2>
    {#if tab === undefined}
      <input bind:this={input} bind:value={name} list="names" placeholder="Uncategorized" aria-labelledby="move-title" autocomplete="off" />
      <datalist id="names">
        {#each app.names as name}<option value={name}></option>{/each}
      </datalist>
    {:else}
      <div>
        {#each targets as { id, name } (id)}
          <label>
            <input type="radio" name="tab" value={id} bind:group={target} />
            {name}
          </label>
        {/each}
      </div>
    {/if}
    <footer>
      <!-- It comes first, but Enter must not press it. -->
      <button type="button" class="button" onclick={() => dialog.close()}>Cancel</button>
      <button class="button main" value="move">Move</button>
    </footer>
  </form>
</dialog>

<style>
  dialog {
    width: min(26rem, 92vw);
    padding: 0;
    border: 0;
    border-radius: 0.9rem;
    background: var(--panel);
    color: inherit;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.7);
  }

  form {
    display: grid;
    gap: 1.25rem;
    padding: 1.75rem;
  }

  form input {
    background: var(--raised);
  }

  h2 {
    margin: 0;
    font-size: 1.25rem;
    font-weight: 600;
  }

  footer {
    display: flex;
    gap: 0.5rem;
    justify-content: flex-end;
  }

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
