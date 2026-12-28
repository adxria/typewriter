<script lang="ts" module>
  const PATHS = {
    back: "M14.5 5 8 12l6.5 7",
    search: "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.5 15.5 20 20",
    mod: "M5 8h4a2.5 2.5 0 1 1 4.6 0H18v4.4a2.5 2.5 0 1 1 0 4.6V21H5z",
    text: "M3 18.5 8 5.5l5 13M4.7 14.5h6.6M20.5 11v7.5M20.5 14.75a3 3.75 0 1 1-6 0 3 3.75 0 0 1 6 0z",
    settings: "M4 8h9M17 8h3M4 16h3M11 16h9M15 5.8v4.4M9 13.8v4.4",
    close: "M6 6l12 12M18 6 6 18",
    copy: "M9 9h11v11H9zM15 9V4H4v11h5",
    done: "M5 12.5l4.5 4.5L19 7.5",
    more: "M4.9 12a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0M11.4 12a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0M17.9 12a.6.6 0 1 0 1.2 0 .6.6 0 1 0-1.2 0",
    open: "M9 5H4v15h15v-5M13 4h7v7M20 4l-9 9",
    play: "M8 5.5v13l10.5-6.5z",
    stop: "M7 7h10v10H7z",
    end: "M12 4v11M7 10.5l5 5 5-5M5 20h14",
  };
</script>

<script lang="ts">
  let { name }: { name: keyof typeof PATHS } = $props();

  const isFilled = $derived(name === "play" || name === "stop");
</script>

<svg viewBox="0 0 24 24" aria-hidden="true" class={{ filled: isFilled }}><path d={PATHS[name]} /></svg>

<style>
  svg {
    display: block;
    width: 1.35rem;
    height: 1.35rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .filled {
    fill: currentColor;
  }
</style>
