<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "../lib/app.svelte";
  import { cleanName } from "../lib/text";

  interface Props {
    name: string;
    /** Gets null if the user cancels. */
    onclose: (name: string | null) => void;
  }
  let { name, onclose }: Props = $props();

  let dialog: HTMLDialogElement;
  let input: HTMLInputElement;

  onMount(() => {
    input.value = name;
    dialog.showModal();
    input.select();
  });

  function close() {
    onclose(dialog.returnValue === "save" ? cleanName(input.value) : null);
  }
</script>

<dialog bind:this={dialog} onclose={close} aria-labelledby="category-title">
  <form method="dialog">
    <h2 id="category-title">Move to a category</h2>
    <input bind:this={input} list="names" placeholder="Uncategorized" aria-labelledby="category-title" autocomplete="off" />
    <datalist id="names">
      {#each app.names as name}<option value={name}></option>{/each}
    </datalist>
    <footer>
      <button type="button" class="button" onclick={() => dialog.close()}>Cancel</button>
      <button class="button main" value="save">Move</button>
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

  form input {
    background: var(--raised);
  }

  form {
    display: grid;
    gap: 1.25rem;
    padding: 1.75rem;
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
</style>
