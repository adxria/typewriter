<script lang="ts" generics="Value extends string">
  interface Props {
    name: string;
    label: string;
    options: [Value, string][];
    value: Value;
    onchange: (value: Value) => void;
  }
  let { name, label, options, value, onchange }: Props = $props();
</script>

<div role="radiogroup" aria-label={label}>
  {#each options as [option, text] (option)}
    <label>
      <input type="radio" {name} value={option} checked={option === value} onchange={() => onchange(option)} />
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
