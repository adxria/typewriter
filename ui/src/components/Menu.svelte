<script lang="ts" module>
  export interface Item {
    label: string;
    run?: () => void;
    href?: string;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  interface Props {
    /** Only asked for when the menu opens. */
    items: () => Item[];
    /** Shown below the items. */
    info?: string;
  }
  let { items, info }: Props = $props();

  const GAP = 6;

  let button: HTMLButtonElement;
  let isOpen = $state(false);
  let wasOpen = false;

  /** Opens below the button, or wherever there is space. */
  function open(menu: HTMLElement) {
    menu.showPopover();
    const from = button.getBoundingClientRect();
    const { width, height } = menu.getBoundingClientRect();
    const top = from.bottom + GAP + height > innerHeight ? from.top - GAP - height : from.bottom + GAP;
    menu.style.top = `${Math.max(top, GAP)}px`;
    menu.style.left = `${Math.min(Math.max(from.right - width, GAP), innerWidth - width - GAP)}px`;
  }
</script>

<svelte:window onscrollcapture={() => (isOpen = false)} onresize={() => (isOpen = false)} />

<!-- Pressing the button of an open menu closes it, so the click must not open it again. -->
<button
  bind:this={button}
  class="icon"
  title="More"
  aria-expanded={isOpen}
  onpointerdown={() => (wasOpen = isOpen)}
  onclick={() => {
    isOpen = !wasOpen;
    wasOpen = false;
  }}
>
  <Icon name="more" />
</button>

{#if isOpen}
  <div popover {@attach open} ontoggle={(event) => event.newState === "closed" && (isOpen = false)}>
    {#each items() as { label, run, href }}
      {#if href}
        <a {href} target="_blank" rel="noopener noreferrer" onclick={() => (isOpen = false)}>{label}</a>
      {:else}
        <button
          onclick={() => {
            isOpen = false;
            run?.();
          }}
        >
          {label}
        </button>
      {/if}
    {/each}
    {#if info}<p>{info}</p>{/if}
  </div>
{/if}

<style>
  div {
    position: fixed;
    inset: auto;
    min-width: 11rem;
    margin: 0;
    padding: 0.4rem;
    border: 1px solid var(--edge);
    border-radius: 0.7rem;
    background: var(--panel);
    box-shadow: 0 8px 28px rgb(0 0 0 / 0.45);
    color: var(--ink);
    font-size: 1rem;
    font-weight: 400;
    line-height: 1.5;
    writing-mode: horizontal-tb;
    user-select: none;
  }

  div :is(a, button) {
    display: block;
    width: 100%;
    padding: 0.45rem 0.8rem;
    border-radius: 0.4rem;
    color: inherit;
    text-align: left;
    text-decoration: none;
  }

  div :is(a, button):is(:hover, :focus-visible) {
    background: var(--raised);
  }

  p {
    margin: 0.4rem 0 0;
    padding: 0.5rem 0.8rem 0.35rem;
    border-top: 1px solid var(--edge);
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
