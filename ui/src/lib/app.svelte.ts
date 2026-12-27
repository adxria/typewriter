import { places } from "./places.svelte";
import { searchable } from "./text";

export interface Line {
  id: number;
  /** Milliseconds since 1970. */
  time: number;
  text: string;
  label?: string;
  game?: string;
}

export interface Link {
  name: string;
  url: string;
}

export interface Settings {
  shortcut: string;
  output: "page" | "clipboard" | "both";
  language: "ja" | "other";
  /** Where text goes that the user grabs. */
  category: string;
  port: number;
  links: Link[];
}

type Change =
  | { type: "all" | "change"; lines: Line[] }
  | { type: "add"; line: Line; grabbed: boolean }
  | { type: "delete"; ids: number[] };

interface Message {
  text: string;
  action?: { label: string; run: () => void };
}

export const NO_SHORTCUT = "none";

/** The category of text without one. */
export const UNCATEGORIZED = "";

/** After a longer break, new text starts a new session. */
const SESSION_BREAK = 2 * 60 * 60 * 1000;

export const categoryOf = (line: Line) => line.game ?? UNCATEGORIZED;
export const labelOf = (line: Line) => line.label ?? "";
export const nameOf = (category: string) => category || "Uncategorized";

/** The address says which category is shown, so that going back works. */
export const addressOf = (category: string) => `#${new URLSearchParams({ category })}`;

const SETTINGS = "#settings";

const readAddress = () => new URLSearchParams(location.hash.slice(1)).get("category");

class App {
  /** Oldest first. */
  lines = $state.raw<Line[]>([]);
  isLoaded = $state(false);
  settings = $state.raw<Settings>({
    shortcut: "",
    output: "both",
    language: "other",
    category: UNCATEGORIZED,
    port: 0,
    links: [],
  });
  /** The category that is shown, or null on the main page. */
  category = $state(readAddress());
  isInSettings = $state(location.hash === SETTINGS);
  hiddenLabels = $state.raw(new Set<string>(JSON.parse(localStorage.getItem("hiddenLabels") ?? "[]")));
  /** A problem that lasts. */
  notice = $state("");
  message = $state.raw<Message | null>(null);
  /** The line that the user wants to see in its category. */
  target: number | null = null;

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
    [...new Set([...this.categories.keys(), this.settings.category])].filter((name) => name !== UNCATEGORIZED).sort(),
  );

  start() {
    addEventListener("hashchange", () => {
      this.category = readAddress();
      this.isInSettings = location.hash === SETTINGS;
    });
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
    events.onopen = () => this.loadSettings();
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
        this.lines = change.lines;
        this.isLoaded = true;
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
    this.showLabel(labelOf(line), true);
    const category = categoryOf(line);
    if (category === this.category) return;
    this.say(`New text in ${nameOf(category)}`, {
      label: "Open",
      run: () => (location.hash = addressOf(category)),
    });
  }

  // ---- Labels ----

  /** Every label in a category, with "" for lines without one. */
  labels(category: string): string[] {
    const labels = [...new Set((this.categories.get(category) ?? []).map(labelOf))].sort();
    // Without any labels there is nothing to filter.
    return labels.join() === "" ? [] : labels;
  }

  visibleLines(category: string): Line[] {
    const lines = this.categories.get(category) ?? [];
    const hidden = new Set(this.labels(category).filter((label) => this.hiddenLabels.has(label)));
    return hidden.size ? lines.filter((line) => !hidden.has(labelOf(line))) : lines;
  }

  showLabel(label: string, isShown: boolean) {
    if (this.hiddenLabels.has(label) === !isShown) return;
    const hidden = new Set(this.hiddenLabels);
    if (isShown) hidden.delete(label);
    else hidden.add(label);
    this.hiddenLabels = hidden;
    localStorage.setItem("hiddenLabels", JSON.stringify([...hidden]));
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
      return "typewriter is not running";
    }
  }

  async remove(ids: number[]) {
    const error = await this.send("POST", "/api/delete", ids);
    if (error) return this.say(`Could not delete: ${error}`);
    this.say(ids.length === 1 ? "Deleted" : `Deleted ${ids.length} texts`, {
      label: "Undo",
      run: async () => {
        const error = await this.send("POST", "/api/restore", ids);
        if (error) this.say(`Could not undo: ${error}`);
      },
    });
  }

  async move(ids: number[], category: string, before: string) {
    const error = await this.send("POST", "/api/move", { ids, game: category });
    if (error) return this.say(`Could not move: ${error}`);
    this.say(`Moved to ${nameOf(category)}`, {
      label: "Undo",
      run: () => this.move(ids, before, category),
    });
  }

  /** Shows a line in its category. */
  open(line: Line) {
    this.showLabel(labelOf(line), true);
    this.target = line.id;
    location.hash = addressOf(categoryOf(line));
  }

  openSettings() {
    this.#before = location.hash || "#home";
    location.hash = SETTINGS;
  }

  closeSettings() {
    location.hash = this.#before;
  }

  /** Returns whether it worked. */
  async loadSettings(): Promise<boolean> {
    const response = await fetch("/api/settings").catch(() => null);
    // The notice about the missing app appears as soon as connecting fails.
    if (!response) return false;
    if (response.ok) this.settings = await response.json();
    else this.say(`Could not read the settings: ${await response.text()}`);
    return response.ok;
  }

  /** Returns what went wrong, or null. */
  changeSettings(changed: Partial<Settings>): Promise<string | null> {
    // One after the other, so that no change is lost.
    const change = this.#changes.then(async () => {
      // The other settings may have been changed in the menu of the app.
      if (!(await this.loadSettings())) return "typewriter is not running";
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

/** Finds out which session each line belongs to: the id of its first line. */
export function findSessions(lines: Line[]): Map<number, number> {
  const sessions = new Map<number, number>();
  let session = 0;
  let last = -Infinity;
  for (const { id, time } of lines) {
    if (time - last > SESSION_BREAK) session = id;
    last = time;
    sessions.set(id, session);
  }
  return sessions;
}

const searchTexts = new WeakMap<Line, string>();

export function contains(line: Line, needle: string): boolean {
  let text = searchTexts.get(line);
  if (text === undefined) {
    text = searchable(line.text);
    searchTexts.set(line, text);
  }
  return text.includes(needle);
}
