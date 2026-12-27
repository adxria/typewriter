<script lang="ts" module>
  const PATHS = {
    back: "M14.5 5 8 12l6.500 7",
    search: "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.5 15.5 20 20",
    filter: "M4 6h16M7 12h10M10.5 18h3",
    text: "M3 18.500 8 5.500l5 13M4.700 14.500h6.600M20.500 11v7.500M20.500 14.750a3 3.750 0 1 1-6 0 3 3.750 0 0 1 6 0z",
    settings: "M4 8h9M17 8h3M4 16h3M11 16h9M15 5.8v4.4M9 13.800v4.4",
    close: "M6 6l12 12M18 6 6 18",
    copy: "M9 9h11v11H9zM15 9V4H4v11h5",
    done: "M5 12.500l4.500 4.500L19 7.500",
    more: "M5.500 12h.01M12 12h.01M18.500 12h.01",
    open: "M9 5H4v15h15v-5M13 4h7v7M20 4l-9 9",
    end: "M12 4v11M7 10.500l5 5 5-5M5 20h14",
  };
</script>

<script lang="ts">
  let { name }: { name: keyof typeof PATHS } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true"><path d={PATHS[name]} /></svg>

<style>
  path[d^="M5.500 12h"] {
    stroke-width: 2.8;
  }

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
</style>
