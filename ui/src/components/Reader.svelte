<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { on } from "svelte/events";
  import { ALL, app, findSessions, isNewScene, nameOf, NO_SHORTCUT, type Line } from "../lib/app.svelte";
  import { fontFamily, options } from "../lib/options.svelte";
  import { places, type Place } from "../lib/places.svelte";
  import Icon from "./Icon.svelte";
  import LineView from "./LineView.svelte";
  import Menu from "./Menu.svelte";

  let { category, tab }: { category: string; tab: string | null } = $props();

  /** Only the lines around the reading position are on the page, so that it
   * stays fast. This many are added at a time. */
  const CHUNK = 80;
  /** More lines are added before the user can see where they end. */
  const MARGIN = 1500;

  const day = new Intl.DateTimeFormat(undefined, { dateStyle: "long", timeStyle: "short" });
  const clock = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });

  let view: HTMLElement;
  let width = $state(0);
  let height = $state(0);

  const lines = $derived(app.linesIn(category, tab));
  const sessions = $derived(findSessions(app.linesIn(category, ALL)));

  const hasPictures = $derived(options.hasPictures && lines.some(({ picture }) => picture));
  const hasSounds = $derived(lines.some(({ sound }) => sound));

  /** The first and last number on the page. */
  let from = $state(0);
  let to = $state(Infinity);
  const shown = $derived(lines.filter(({ id }) => id >= from && id <= to));

  let place: Place | null = null;
  /** The page is about to show a different place. */
  let isMoving = false;
  /** Where the user was before jumping somewhere else. */
  let before = $state.raw<{ place: Place | null; tab: string | null } | null>(null);
  /** Looking up a search result does not change where the user has stopped. */
  let isPeeking = $state(false);
  let target = $state<number | null>(null);
  /** The line that the user points at. It stays the same while they are in
   * the popup of a dictionary. */
  let pointed = $state<number | null>(null);
  const isFocusing = $derived(options.isFocused && shown.some(({ id }) => id === pointed));

  const unread = $derived(app.unread(category, tab));
  /** New text starts at this line. */
  let mark = $state<number | null>(null);
  let isAtEnd = $state(true);
  /** Whether the unread text simply continues below what is on the screen. */
  let isNext = $state(true);
  /** Everything after this line has arrived while the page was open. */
  const newest = untrack(() => lines.at(-1)?.id ?? 0);
  const hasArrived = $derived((unread.at(-1)?.id ?? 0) > newest);

  untrack(() => {
    const first = unread[0]?.id;
    if (first !== lines[0]?.id) mark = first ?? null;
    if (app.target !== null) {
      before = { place: places.place(category, app.target.before), tab: app.target.before };
      isPeeking = true;
      target = app.target.line;
      app.target = null;
      goTo({ line: target, offset: innerHeight / 4 });
    } else {
      goTo(places.place(category, tab));
    }
  });

  /** Puts the lines around a place on the page. */
  function goTo(goal: Place | null) {
    isMoving = true;
    if (!goal) {
      from = 0;
      to = lines[CHUNK]?.id ?? Infinity;
      place = null;
      return;
    }
    const found = lines.findIndex(({ id }) => id >= goal.line);
    const index = found < 0 ? lines.length - 1 : found;
    from = index > CHUNK ? lines[index - CHUNK].id : 0;
    to = index + CHUNK < lines.length ? lines[index + CHUNK].id : Infinity;
    const line = lines[index]?.id;
    // If the line was deleted, the next one takes its place.
    place = line === undefined ? null : { line, offset: goal.line === line ? goal.offset : 0 };
  }

  // ---- Measuring, in the direction of the text ----

  // The last scrolling may be reported after the view is gone.
  const articles = () => [...(view?.querySelectorAll<HTMLElement>("article") ?? [])];
  const idOf = (article: HTMLElement) => Number(article.dataset.id);
  const size = () => (options.isVertical ? view.clientWidth : view.clientHeight);

  function startOf(article: HTMLElement): number {
    const box = article.getBoundingClientRect();
    const frame = view.getBoundingClientRect();
    return options.isVertical ? frame.right - box.right : box.top - frame.top;
  }

  function endOf(article: HTMLElement): number {
    const box = article.getBoundingClientRect();
    return startOf(article) + (options.isVertical ? box.width : box.height);
  }

  function scroll(distance: number) {
    if (options.isVertical) view.scrollLeft -= distance;
    else view.scrollTop += distance;
  }

  /** Finds the first article for which this is true. It is for all later ones. */
  function firstWhere(all: HTMLElement[], test: (article: HTMLElement) => boolean): number {
    let low = 0;
    let high = all.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (test(all[middle])) high = middle;
      else low = middle + 1;
    }
    return low;
  }

  // ---- The reading position ----

  function measure(all: HTMLElement[]): Place {
    const first = all[Math.min(firstWhere(all, (it) => endOf(it) > 0), all.length - 1)];
    return { line: idOf(first), offset: startOf(first) };
  }

  /** Notices what is on the screen now. */
  function look() {
    const all = articles();
    if (!all.length) {
      isAtEnd = true;
      return;
    }
    place = measure(all);

    const next = firstWhere(all, (it) => startOf(it) >= size());
    isAtEnd = to === Infinity && next === all.length;
    const hadUnread = unread.length > 0;
    if (!isPeeking) {
      // Nobody reads a page that is in the background.
      const last = document.hidden ? 0 : idOf(all[Math.max(next - 1, 0)]);
      places.set(category, tab, { place, seen: Math.max(places.seen(category, tab), last) });
    }
    isNext = next < all.length && idOf(all[next]) === unread[0]?.id;
    if (mark === null || !hadUnread) mark = unread[0]?.id ?? mark;

    if (from > 0 && startOf(all[0]) > -MARGIN) {
      const index = lines.findIndex(({ id }) => id >= from);
      from = index > CHUNK ? lines[index - CHUNK].id : 0;
    }
    if (to < Infinity && endOf(all[all.length - 1]) < size() + MARGIN) {
      const index = lines.findLastIndex(({ id }) => id <= to);
      to = index + CHUNK < lines.length ? lines[index + CHUNK].id : Infinity;
    }
  }

  /** Whatever changes around it, the text that the user reads stays in place. */
  function hold() {
    isMoving = false;
    // Everything around this place was deleted or moved away.
    if (!shown.length && lines.length) return goTo(place);
    if (place) {
      const goal = place;
      const all = articles();
      const article = all.find((it) => idOf(it) >= goal.line) ?? all.at(-1);
      if (article) {
        const isSame = idOf(article) === goal.line;
        const distance = startOf(article) - (isSame ? Math.max(goal.offset, 1 - (endOf(article) - startOf(article))) : 0);
        if (Math.abs(distance) >= 1) scroll(distance);
      }
    }
    look();
  }

  // The last scrolling may not have been noticed yet.
  $effect.pre(() => {
    shown;
    // At first, there is nothing on the page.
    if (isMoving) return;
    untrack(() => {
      const all = articles();
      if (all.length) place = measure(all);
    });
  });

  let wasVertical = options.isVertical;
  $effect(() => {
    shown;
    width;
    height;
    options.size;
    options.leading;
    options.length;
    options.isJoined;
    hasPictures;
    hasSounds;
    fontFamily();
    // The distance means nothing in the other direction.
    if (options.isVertical !== wasVertical && place) place.offset = 0;
    wasVertical = options.isVertical;
    untrack(hold);
  });

  /** The keys for scrolling only work while this has the focus. */
  const focus = () => view.focus({ preventScroll: true });

  /** Changes the position, even if the same lines stay on the page. */
  function jump(goal: Place | null) {
    // The button that was pressed may disappear.
    focus();
    goTo(goal);
    if (!goal) view.scrollTo(0, 0);
    requestAnimationFrame(hold);
  }

  function showUnread() {
    isPeeking = false;
    before = null;
    mark = unread[0].id;
    jump({ line: unread[0].id, offset: size() / 5 });
  }

  function showStart() {
    before ??= { place, tab };
    isPeeking = false;
    jump(null);
  }

  function showEnd() {
    if (!lines.length) return;
    before ??= { place, tab };
    isPeeking = false;
    jump({ line: lines[lines.length - 1].id, offset: size() / 2 });
  }

  function goBack() {
    const old = before;
    before = null;
    isPeeking = false;
    // The other tab opens at its place by itself.
    if (old && old.tab !== tab) app.showTab(category, old.tab);
    else if (old) jump(old.place);
  }

  function stayHere() {
    before = null;
    isPeeking = false;
    focus();
    look();
  }

  // Turning the wheel moves vertical text sideways.
  $effect(() => {
    if (!options.isVertical) return;
    return on(
      view,
      "wheel",
      (event) => {
        if (event.shiftKey || event.ctrlKey || !event.deltaY) return;
        event.preventDefault();
        const step = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 40 : 1;
        view.scrollLeft -= event.deltaY * step;
      },
      { passive: false },
    );
  });

  function onkeydown(event: KeyboardEvent) {
    if (event.target !== view || event.altKey || event.metaKey) return;
    if (event.key === "Home") showStart();
    else if (event.key === "End") showEnd();
    else if (options.isVertical && ["PageDown", "PageUp", " "].includes(event.key)) {
      const isBack = event.key === "PageUp" || event.shiftKey;
      scroll(size() * (isBack ? -0.85 : 0.85));
    } else return;
    event.preventDefault();
  }

  function onpointerover(event: PointerEvent) {
    const article = (event.target as Element).closest<HTMLElement>("article");
    pointed = article && idOf(article);
  }

  onMount(focus);

  /** Only the lines in this tab. */
  const idsOf = (session: Line) => lines.map(({ id }) => id).filter((id) => sessions.get(id) === session);

  function menuOf(session: Line) {
    const items = [{ label: "Move to a category", run: () => (app.moving = { ids: idsOf(session), category }) }];
    // Moving everything together would mix up the tabs.
    if (tab !== ALL && app.targets(category, tab).length) {
      items.push({ label: "Move to another tab", run: () => (app.moving = { ids: idsOf(session), category, tab }) });
    }
    return [...items, { label: "Delete all of this", run: () => app.remove(idsOf(session)) }];
  }

  const emptyText = $derived.by(() => {
    if (tab) return "There is no text in this tab yet.";
    if (!app.canGrab || app.settings.category !== category || app.settings.output === "clipboard") return "There is no text here yet.";
    if (app.settings.shortcut === NO_SHORTCUT) return "There is no text here yet. The shortcut is turned off in the settings.";
    return `There is no text here yet. Press ${app.settings.shortcut} in the game and drag a box over some text.`;
  });
</script>

<svelte:document onvisibilitychange={() => document.hidden || look()} />

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<main
  bind:this={view}
  bind:clientWidth={width}
  bind:clientHeight={height}
  class={{ vertical: options.isVertical, joined: options.isJoined, pictures: hasPictures, sounds: hasSounds }}
  tabindex="0"
  aria-label={nameOf(category)}
  onscroll={look}
  {onpointerover}
  {onkeydown}
>
  <div class="column">
    {#each shown as line, index (line.id)}
      {const session = $derived(sessions.get(line.id)!)}
      {#if index ? sessions.get(shown[index - 1].id) !== session : from === 0}
        <h2 class="row">
          <span>{day.format(session.time)}</span>
          <Menu items={() => menuOf(session)} />
        </h2>
      {:else if index && isNewScene(shown[index - 1], line)}
        <p class="row scene"><span>{clock.format(line.time)}</span></p>
      {/if}
      {#if line.id === mark}<p class="row mark"><span>New</span></p>{/if}
      <LineView {line} isTarget={line.id === target} isDimmed={isFocusing && line.id !== pointed} />
    {/each}
  </div>
  {#if !lines.length}<p class="empty">{emptyText}</p>{/if}
</main>

<div class="jumps">
  {#if before}
    <button class="jump" onclick={goBack}>Back to your place</button>
    <button class="jump" onclick={stayHere} title="Continue from here"><Icon name="close" /></button>
  {/if}
  {#if unread.length && !isPeeking && (hasArrived || !isNext)}
    <button class="jump new" onclick={showUnread}>{unread.length} new</button>
  {/if}
  {#if !isAtEnd}
    <button class="jump" onclick={showEnd} title="Go to the end"><Icon name="end" /></button>
  {/if}
</div>

<style>
  /* The position is kept by hand, in both directions. */
  main {
    overflow-anchor: none;
    outline: 0;
  }

  /* The space below leaves room for dictionary popups. */
  .column {
    padding: 1.5rem 1.5rem 45vh;
  }

  .vertical {
    writing-mode: vertical-rl;
    overflow: auto hidden;
  }

  .vertical .column {
    height: 100%;
    padding: 0 3rem 0.75rem 45vw;
  }

  .row {
    user-select: none;
  }

  h2 {
    align-items: center;
    padding-block: 3.5rem 1.5rem;
    color: var(--soft);
  }

  h2 :global(.icon) {
    justify-self: end;
    color: var(--muted);
  }

  h2:not(:hover, :has(:focus-visible, :global([aria-expanded="true"]))) :global(.icon) {
    opacity: 0;
  }

  .mark {
    padding-block: 1rem;
    color: var(--new);
  }

  .scene {
    padding-block: 2.25rem 1.25rem;
    color: var(--muted);
    font-size: 0.9375rem;
  }

  :is(.mark, .scene) span {
    display: flex;
    gap: 1rem;
    align-items: center;
  }

  :is(.mark, .scene) span::after {
    flex: 1;
    border-block-start: 1px solid var(--edge);
    content: "";
  }

  .mark span::after {
    border-color: var(--red);
  }

  .vertical .row {
    height: 100%;
  }

  .empty {
    max-width: 28rem;
    margin: 30vh auto;
    padding: 0 1.5rem;
    color: var(--soft);
    text-align: center;
    text-wrap: balance;
    writing-mode: horizontal-tb;
  }

  .jumps {
    position: absolute;
    right: 1.5rem;
    bottom: 1.5rem;
    display: flex;
    gap: 0.5rem;
  }

  .jump {
    display: grid;
    place-items: center;
    min-width: 2.75rem;
    height: 2.75rem;
    padding: 0 0.7rem;
    border-radius: 0.5rem;
    background: var(--raised);
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.35);
  }

  .jump:hover {
    background: var(--edge);
  }

  .new {
    padding: 0 1.1rem;
    color: var(--new);
    font-weight: 600;
  }
</style>
