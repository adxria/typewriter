import { places } from "./places.svelte";
import { load, save } from "./storage";
import { countPictures, countTexts, searchable } from "./text";

export interface Line {
  id: number;
  /** Milliseconds since 1970. */
  time: number;
  text: string;
  /** The id of its tab. Text that the user has grabbed has none. */
  tab?: string;
  game?: string;
  /** The size of its picture in bytes, if there is one. */
  picture?: number;
  /** The same for its sound. */
  sound?: number;
}

/** The tabs of a game, as its mod has sent them. */
interface Mod {
  listed: { id: string; name: string }[];
  /** Tabs that the mod had before. */
  old: { id: string; name: string }[];
}

export interface Tab {
  id: string | null;
  name: string;
  /** The mod no longer lists this tab, but there is still text in it. */
  isOld: boolean;
}

/** Texts that the user wants to move to another category, or to another tab if
 * this says which tab they are in. */
export interface Moving {
  ids: number[];
  category: string;
  tab?: string;
}

export interface Link {
  name: string;
  url: string;
}

export interface Settings {
  shortcut: string;
  output: "page" | "clipboard" | "both";
  language: "ja" | "other";
  /** Whether pictures are saved with new texts. */
  pictures: boolean;
  /** Whether the sound of new lines is saved. */
  sound: boolean;
  /** Where text goes that the user grabs. */
  category: string;
  port: number;
  links: Link[];
}

type Change =
  | { type: "all"; lines: Line[]; tabs: Record<string, Mod> }
  | { type: "tabs"; tabs: Record<string, Mod> }
  | { type: "change"; lines: Line[] }
  | { type: "add"; line: Line; grabbed: boolean }
  | { type: "delete"; ids: number[] };

interface Message {
  text: string;
  action?: { label: string; run: () => void };
}

export const NO_SHORTCUT = "none";

const NOT_RUNNING = "typewriter is not running";

/** The category of text without one. */
export const UNCATEGORIZED = "";

/** The tab with every text of a category. */
export const ALL = null;
/** The tab with the text that the user has grabbed. */
const OCR = "";

/** After a longer break, new text starts a new session. */
const SESSION_BREAK = 2 * 60 * 60 * 1000;
/** After a shorter one, it starts a new scene. */
const SCENE_BREAK = 30 * 1000;

export const categoryOf = (line: Line) => line.game ?? UNCATEGORIZED;
export const tabOf = (line: Line) => line.tab ?? OCR;
/** The time makes sure that the browser never shows an older picture. */
export const pictureOf = (line: Line) => `/api/pictures/${line.id}?${line.time}`;
export const nameOf = (category: string) => category || "Uncategorized";

/** The address says which category is shown, so that going back works. */
export const addressOf = (category: string) => `#${new URLSearchParams({ category })}`;
export const modAddressOf = (mod: string) => `#${new URLSearchParams({ mod })}`;

const SETTINGS = "#settings";

class App {
  /** Oldest first. */
  lines = $state.raw<Line[]>([]);
  isLoaded = $state(false);
  settings = $state.raw<Settings>({
    shortcut: "",
    output: "both",
    language: "other",
    pictures: true,
    sound: true,
    category: UNCATEGORIZED,
    port: 0,
    links: [],
  });
  #address = $state(location.hash);
  /** The category that is shown, or null on the main page. */
  category = $derived(new URLSearchParams(this.#address.slice(1)).get("category"));
  /** The game whose mod is shown. */
  mod = $derived(new URLSearchParams(this.#address.slice(1)).get("mod"));
  isInSettings = $derived(this.#address === SETTINGS);
  /** What the mods of each game have sent. */
  mods = $state.raw<Record<string, Mod>>({});
  /** The tab that was used last in each category. */
  #lastTabs = $state.raw<Record<string, string | null>>(load("tabs", {}));
  /** The tab that is shown. */
  tab = $derived(this.category === null ? ALL : this.#tabIn(this.category));
  /** Old tabs in each category that the user does not want to hear about. */
  #ignored = $state.raw<Record<string, string[]>>(load("ignoredTabs", {}));
  moving = $state.raw<Moving | null>(null);
  /** The line whose picture is shown in full size. */
  enlarged = $state.raw<Line | null>(null);
  /** The id of the line that can be heard. */
  playing = $state<number | null>(null);
  #audio = new Audio();
  isSearching = $state(false);
  /** A problem with the connection. */
  notice = $state("");
  /** Whether the app can grab text from the screen on this desktop. */
  canGrab = $state(true);
  /** Whether it notices the shortcut by itself. */
  hasShortcut = $state(true);
  /** Whether the page loses the keyboard while a shortcut is recorded. */
  recordingTakesFocus = $state(false);
  /** A mistake in the settings file. */
  mistake = $state("");
  message = $state.raw<Message | null>(null);
  /** The line that the user wants to see in its category, and the tab that they
   * were in before. */
  target: { line: number; before: string | null } | null = null;

  /** The address to return to from the settings. */
  #before = "#home";
  #changes: Promise<unknown> = Promise.resolve();
  #events: EventSource | null = null;
  #retryTimer = 0;
  #messageTimer = 0;
  // Browsers only allow a few connections to the same address, and each
  // connected tab uses one all the time. So only the tab that was used last is
  // connected.
  #otherTabs = new BroadcastChannel("typewriter");

  /** All categories with their lines. */
  categories = $derived.by(() => {
    const categories = new Map<string, Line[]>();
    for (const line of this.lines) {
      const category = categoryOf(line);
      const lines = categories.get(category);
      if (lines) lines.push(line);
      else categories.set(category, [line]);
    }
    return categories;
  });

  /** The names that text can be moved to. */
  names = $derived(
    [...new Set([...this.categories.keys(), ...Object.keys(this.mods), this.settings.category])].filter((name) => name !== UNCATEGORIZED).sort(),
  );

  start() {
    addEventListener("hashchange", () => this.#arrive());
    this.#audio.onended = () => (this.playing = null);
    this.#otherTabs.onmessage = () => {
      this.#disconnect();
      this.notice = "This page is open in another tab. Click here to use this one.";
    };
    const connectIfUsed = () => {
      if (!this.#events && !document.hidden) this.#connect();
    };
    addEventListener("visibilitychange", connectIfUsed);
    addEventListener("focus", () => {
      connectIfUsed();
      // The menu of the app can change where text goes.
      this.loadSettings();
    });
    connectIfUsed();
  }

  #connect() {
    this.#disconnect();
    this.#otherTabs.postMessage("connected");
    const events = new EventSource("/api/events");
    this.#events = events;
    // The settings may be different after the app was started again.
    events.onopen = () => {
      this.loadSettings();
      this.#loadFeatures();
    };
    events.onmessage = ({ data }) => {
      this.notice = "";
      this.#receive(JSON.parse(data));
    };
    events.onerror = () => {
      this.notice = "typewriter is not running. This page connects again as soon as you start it.";
      // Browsers do not always try again by themselves.
      if (events.readyState === EventSource.CLOSED) {
        this.#retryTimer = setTimeout(() => this.#connect(), 2000);
      }
    };
  }

  #disconnect() {
    clearTimeout(this.#retryTimer);
    this.#events?.close();
    this.#events = null;
  }

  #receive(change: Change) {
    switch (change.type) {
      case "all":
        places.reload(change.lines);
        this.mods = change.tabs;
        this.lines = change.lines;
        this.isLoaded = true;
        break;
      case "tabs":
        this.mods = change.tabs;
        break;
      case "add":
        this.lines = [...this.lines, change.line];
        if (change.grabbed) this.#announce(change.line);
        break;
      case "change": {
        const lines = new Map(this.lines.map((line) => [line.id, line]));
        for (const line of change.lines) lines.set(line.id, line);
        this.lines = [...lines.values()].sort((a, b) => a.id - b.id);
        break;
      }
      case "delete": {
        const ids = new Set(change.ids);
        this.lines = this.lines.filter((line) => !ids.has(line.id));
        break;
      }
    }
  }

  /** The user has just asked for this text, so it must not stay unnoticed. */
  #announce(line: Line) {
    const category = categoryOf(line);
    const isHere = category === this.category;
    const isShown = this.#isShown(line);
    if (isHere && isShown && !this.isSearching) return;
    this.say(`New text in ${isHere && !isShown ? "OCR" : nameOf(category)}`, {
      label: "Open",
      run: () => {
        if (!this.#isShown(line)) this.showTab(category, tabOf(line));
        this.#go(addressOf(category));
      },
    });
  }

  // ---- Tabs ----

  /** The tabs of a category, or none if there is only text from the user. */
  tabs(category: string): Tab[] {
    const { listed = [], old = [] } = this.mods[category] ?? {};
    const names = new Map(old.map(({ id, name }) => [id, name]));
    const used = new Set(this.linesIn(category, ALL).map(tabOf));
    used.delete(OCR);
    for (const { id } of listed) used.delete(id);
    const tabs = listed.map((tab) => ({ ...tab, isOld: false }));
    // Small mods do not send a list. Then there are no old tabs.
    for (const id of [...used].sort()) tabs.push({ id, name: names.get(id) ?? id, isOld: listed.length > 0 });
    if (!tabs.length) return [];
    const all = [{ id: ALL, name: "All", isOld: false }, ...tabs];
    // It may have text from another computer, or from a mod without tabs.
    const hasOther = this.canGrab || this.linesIn(category, OCR).length > 0;
    return hasOther ? [...all, { id: OCR, name: "OCR", isOld: false }] : all;
  }

  /** Tabs that the mod no longer lists, but that still have text. */
  oldTabs(category: string) {
    return this.tabs(category).flatMap(({ id, name, isOld }) => (isOld && id !== ALL ? { id, name } : []));
  }

  /** The tabs that text from this tab can be moved to. */
  targets(category: string, tab: string) {
    return this.tabs(category).flatMap(({ id, name, isOld }) => (id === ALL || id === tab || isOld ? [] : { id, name }));
  }

  #tabIn(category: string): string | null {
    const tab = this.#lastTabs[category] ?? ALL;
    // It may be gone by now.
    return this.tabs(category).some(({ id }) => id === tab) ? tab : ALL;
  }

  #isShown(line: Line): boolean {
    const tab = this.#tabIn(categoryOf(line));
    return tab === ALL || tab === tabOf(line);
  }

  showTab(category: string, tab: string | null) {
    this.#lastTabs = { ...this.#lastTabs, [category]: tab };
    save("tabs", this.#lastTabs);
  }

  /** Shows the next tab, or an earlier one with -1. */
  turnTab(step: number) {
    if (this.category === null) return;
    const tabs = this.tabs(this.category);
    if (!tabs.length) return;
    const index = tabs.findIndex(({ id }) => id === this.tab);
    this.showTab(this.category, tabs[(index + step + tabs.length) % tabs.length].id);
  }

  linesIn(category: string, tab: string | null): Line[] {
    const lines = this.categories.get(category) ?? [];
    return tab === ALL ? lines : lines.filter((line) => tabOf(line) === tab);
  }

  /** Text counts as read after it was on the screen, in its own tab or in the
   * one with everything. */
  unread(category: string, tab: string | null = ALL): Line[] {
    const seen = places.seen(category, ALL);
    return this.linesIn(category, tab).filter(
      (line) => line.id > seen && line.id > places.seen(category, tabOf(line)),
    );
  }

  /** Old tabs that the user should know about. */
  stuck(category: string) {
    const ignored = this.#ignored[category] ?? [];
    return this.oldTabs(category).filter(({ id }) => !ignored.includes(id));
  }

  ignoreStuck(category: string) {
    this.#ignored = { ...this.#ignored, [category]: this.oldTabs(category).map(({ id }) => id) };
    save("ignoredTabs", this.#ignored);
  }

  async forget(game: string) {
    const error = await this.send("DELETE", "/api/tabs", game);
    if (error) return this.say(`Could not remove it: ${error}`);
    this.#go("#home");
  }

  // ---- Sound ----

  /** Plays the sound of a line, or stops it. */
  async play(line: Line) {
    this.#audio.pause();
    if (this.playing === line.id) {
      this.playing = null;
      return;
    }
    this.playing = line.id;
    this.#audio.src = `/api/sounds/${line.id}?${line.time}`;
    try {
      await this.#audio.play();
    } catch (error) {
      // Another line was played before this one had loaded.
      if ((error as Error).name === "AbortError") return;
      this.playing = null;
      this.say("Could not play the sound");
    }
  }

  // ---- Messages ----

  say(text: string, action?: Message["action"]) {
    this.message = { text, action };
    clearTimeout(this.#messageTimer);
    this.#messageTimer = setTimeout(() => (this.message = null), 8000);
  }

  // ---- Changes by the user ----

  /** Returns what went wrong, or null. */
  async send(method: string, path: string, body: unknown): Promise<string | null> {
    try {
      const response = await fetch(path, { method, body: JSON.stringify(body) });
      return response.ok ? null : await response.text();
    } catch {
      return NOT_RUNNING;
    }
  }

  remove(ids: number[]) {
    return this.#delete("/api", ids, ids.length === 1 ? "Deleted" : `Deleted ${ids.length} texts`);
  }

  /** Deletes the pictures of these lines, but not their text. */
  removePictures(ids: number[]) {
    return this.#delete("/api/pictures", ids, `Deleted ${countPictures(ids.length)}`);
  }

  /** Deletes the sound of these lines, but not their text. */
  removeSounds(ids: number[]) {
    return this.#delete("/api/sounds", ids, `Deleted the sound of ${countTexts(ids.length)}`);
  }

  async #delete(path: string, ids: number[], done: string) {
    const error = await this.send("POST", `${path}/delete`, ids);
    if (error) return this.say(`Could not delete: ${error}`);
    this.say(done, {
      label: "Undo",
      run: async () => {
        const error = await this.send("POST", `${path}/restore`, ids);
        if (error) this.say(`Could not undo: ${error}`);
      },
    });
  }

  async move(ids: number[], category: string, before: string) {
    const moved = new Set(ids);
    const tabs = new Set(this.linesIn(before, ALL).filter(({ id }) => moved.has(id)).map(tabOf));
    const read = [...tabs].filter((tab) => !this.unread(category, tab).length);
    const error = await this.send("POST", "/api/move", { ids, game: category });
    if (error) return this.say(`Could not move: ${error}`);
    // A new category opens where the user was in the old one.
    if (!places.place(category, ALL)) {
      places.set(category, ALL, { place: places.place(before, ALL), seen: places.seen(category, ALL) });
    }
    for (const tab of read) places.inherit(category, tab, before, tab);
    this.say(`Moved to ${nameOf(category)}`, {
      label: "Undo",
      run: () => this.move(ids, before, category),
    });
  }

  async moveToTab(ids: number[], category: string, tab: string, before: string) {
    const isRead = !this.unread(category, tab).length;
    const error = await this.send("POST", "/api/move", { ids, tab });
    if (error) return this.say(`Could not move: ${error}`);
    if (isRead) places.inherit(category, tab, category, before);
    const name = this.tabs(category).find(({ id }) => id === tab)?.name ?? tab;
    this.say(`Moved to ${name}`, {
      label: "Undo",
      run: () => this.moveToTab(ids, category, before, tab),
    });
  }

  /** Shows a line in its category. */
  open(line: Line) {
    const category = categoryOf(line);
    this.target = { line: line.id, before: this.#tabIn(category) };
    if (!this.#isShown(line)) this.showTab(category, ALL);
    this.#go(addressOf(category));
  }

  /** The browser only reports a new address later, when the category before may
   * have used the target already. */
  #go(address: string) {
    location.hash = address;
    this.#arrive();
  }

  #arrive() {
    this.#address = location.hash;
    // Choosing something else ends the search.
    this.isSearching = false;
  }

  openSettings() {
    this.#before = location.hash || "#home";
    this.#go(SETTINGS);
  }

  closeSettings() {
    this.#go(this.#before);
  }

  async #loadFeatures() {
    const response = await fetch("/api/features").catch(() => null);
    if (!response?.ok) return;
    const features = await response.json();
    this.canGrab = features.grab;
    this.hasShortcut = features.shortcut;
    this.recordingTakesFocus = features.recordingTakesFocus;
  }

  /** How the user starts grabbing text, or null if they have turned it off. */
  get wayToGrab(): string | null {
    if (!this.hasShortcut) return "Press your key for typewriter";
    return this.settings.shortcut === NO_SHORTCUT ? null : `Press ${this.settings.shortcut}`;
  }

  /** Returns what went wrong, or null. */
  async loadSettings(): Promise<string | null> {
    try {
      const response = await fetch("/api/settings");
      if (response.ok) this.settings = await response.json();
      this.mistake = response.ok ? "" : await response.text();
      return this.mistake || null;
    } catch {
      return NOT_RUNNING;
    }
  }

  /** Returns what went wrong, or null. */
  changeSettings(changed: Partial<Settings>): Promise<string | null> {
    // One after the other, so that no change is lost.
    const change = this.#changes.then(async () => {
      // The other settings may have been changed in the menu of the app.
      const mistake = await this.loadSettings();
      if (mistake) return mistake;
      const settings = { ...this.settings, ...changed };
      const error = await this.send("PUT", "/api/settings", settings);
      if (error) return error;
      this.settings = settings;
      if (settings.port !== Number(location.port)) {
        // The page has moved to a new address.
        this.#disconnect();
        location.port = String(settings.port);
      }
      return null;
    });
    this.#changes = change;
    return change;
  }
}

export const app = new App();

/** Finds the first line of the session that each line belongs to. */
export function findSessions(lines: Line[]): Map<number, Line> {
  const sessions = new Map<number, Line>();
  let first: Line | undefined;
  let last = 0;
  for (const line of lines) {
    if (!first || line.time - last > SESSION_BREAK) first = line;
    last = line.time;
    sessions.set(line.id, first);
  }
  return sessions;
}

/** Whether something else has happened in the game between two lines. */
export const isNewScene = (before: Line, line: Line) => line.time - before.time > SCENE_BREAK;

const searchTexts = new WeakMap<Line, string>();

export function contains(line: Line, needle: string): boolean {
  let text = searchTexts.get(line);
  if (text === undefined) {
    text = searchable(line.text);
    searchTexts.set(line, text);
  }
  return text.includes(needle);
}
