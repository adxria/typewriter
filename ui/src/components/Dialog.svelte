<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  interface Props {
    title: string;
    /** Gets the value of the button that was pressed, or "" if the user cancels. */
    onclose: (value: string) => void;
    children: Snippet;
  }
  let { title, onclose, children }: Props = $props();

  let dialog: HTMLDialogElement;
  onMount(() => dialog.showModal());
</script>

<dialog bind:this={dialog} onclose={() => onclose(dialog.returnValue)} aria-labelledby="dialog-title">
  <form method="dialog">
    <h2 id="dialog-title">{title}</h2>
    {@render children()}
    <footer>
      <!-- It comes first, but Enter must not press it. -->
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

  form {
    display: grid;
    gap: 1.25rem;
    padding: 1.75rem;
  }

  form :global(:is(input, select)) {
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
</style>
