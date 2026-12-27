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

const NOT_RUNNING = "typewriter is not running";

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
  #address = $state(location.hash);
  /** The category that is shown, or null on the main page. */
  category = $derived(new URLSearchParams(this.#address.slice(1)).get("category"));
  isInSettings = $derived(this.#address === SETTINGS);
  hiddenLabels = $state.raw(new Set<string>(JSON.parse(localStorage.getItem("hiddenLabels") ?? "[]")));
  /** A problem with the connection. */
  notice = $state("");
  /** A mistake in the settings file. */
  mistake = $state("");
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
    addEventListener("hashchange", () => (this.#address = location.hash));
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
      run: () => this.#go(addressOf(category)),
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
      return NOT_RUNNING;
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
    places.inherit(category, before);
    this.say(`Moved to ${nameOf(category)}`, {
      label: "Undo",
      run: () => this.move(ids, before, category),
    });
  }

  /** Shows a line in its category. */
  open(line: Line) {
    this.showLabel(labelOf(line), true);
    this.target = line.id;
    this.#go(addressOf(categoryOf(line)));
  }

  /** The browser only reports a new address later, when the category before may
   * have used the target already. */
  #go(address: string) {
    location.hash = address;
    this.#address = location.hash;
  }

  openSettings() {
    this.#before = location.hash || "#home";
    this.#go(SETTINGS);
  }

  closeSettings() {
    this.#go(this.#before);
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

const searchTexts = new WeakMap<Line, string>();

export function contains(line: Line, needle: string): boolean {
  let text = searchTexts.get(line);
  if (text === undefined) {
    text = searchable(line.text);
    searchTexts.set(line, text);
  }
  return text.includes(needle);
}
