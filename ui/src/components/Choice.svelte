<script lang="ts" generics="Value extends string">
  interface Props {
    name: string;
    label: string;
    options: [Value, string][];
    value: Value;
    /** Returns whether the new value is in use. */
    onchange: (value: Value) => Promise<boolean>;
  }
  let { name, label, options, value, onchange }: Props = $props();

  const inputs: HTMLInputElement[] = [];

  async function choose(option: Value) {
    if (await onchange(option)) return;
    for (const input of inputs) input.checked = input.value === value;
  }
</script>

<div role="radiogroup" aria-label={label}>
  {#each options as [option, text], index}
    <label>
      <input
        bind:this={inputs[index]}
        type="radio"
        {name}
        value={option}
        checked={option === value}
        onchange={() => choose(option)}
      />
      {text}
    </label>
  {/each}
</div>

<style>
  div {
    display: flex;
    flex: none;
    padding: 0.25rem;
    border-radius: 0.6rem;
    background: var(--panel);
    user-select: none;
  }

  label {
    flex: 1;
    padding: 0.4rem 1.1rem;
    border-radius: 0.4rem;
    color: var(--soft);
    text-align: center;
    white-space: nowrap;
    cursor: pointer;
  }

  label:hover {
    color: var(--ink);
  }

  label:has(:checked) {
    background: var(--selected);
    color: #fff;
  }

  label:has(:focus-visible) {
    outline: 2px solid var(--accent);
  }

  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
</style>
