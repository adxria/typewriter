import type { Line } from "./app.svelte";
import { load, save } from "./storage";

/** Where the user has stopped reading in a tab. */
export interface Place {
  /** The first line on the screen. */
  line: number;
  /** Its distance from the edge in pixels, which is negative if it is cut off. */
  offset: number;
}

interface Progress {
  place: Place | null;
  /** The newest line that has been on the screen. */
  seen: number;
}

const KEY = "progress";
const SAVE_DELAY = 300;

/** The tab with everything uses only the name of the category. Names are always on
 * one line. */
const keyOf = (category: string, tab: string | null) => (tab === null ? category : `${category}\n${tab}`);

class Places {
  #progress = $state.raw<Record<string, Progress>>(load(KEY, {}));
  #timer = 0;

  constructor() {
    addEventListener("pagehide", () => this.#save());
  }

  /** A tab that was never opened starts where the user is in the category. */
  place(category: string, tab: string | null): Place | null {
    return (this.#progress[keyOf(category, tab)] ?? this.#progress[category])?.place ?? null;
  }

  seen(category: string, tab: string | null): number {
    return this.#progress[keyOf(category, tab)]?.seen ?? 0;
  }

  set(category: string, tab: string | null, progress: Progress) {
    this.#progress = { ...this.#progress, [keyOf(category, tab)]: progress };
    if (!this.#timer) this.#timer = setTimeout(() => this.#save(), SAVE_DELAY);
  }

  /** Text that was moved has been read as far as before. This is only for tabs
   * without unread text, which would count as read too. */
  inherit(category: string, tab: string, oldCategory: string, oldTab: string) {
    const seen = Math.max(
      this.seen(category, tab),
      this.seen(oldCategory, null),
      this.seen(oldCategory, oldTab),
    );
    const place = this.place(category, tab) ?? this.place(oldCategory, oldTab);
    this.set(category, tab, { place, seen });
  }

  /** Reads what is saved, because another tab may have been used. */
  reload(lines: Line[]) {
    this.#save();
    if (localStorage.getItem(KEY) === null) {
      // On the first visit, only text from now on is new.
      this.#progress = Object.fromEntries(
        lines.map(({ id, game }) => [game ?? "", { place: { line: id, offset: innerHeight / 3 }, seen: id }]),
      );
      save(KEY, this.#progress);
      return;
    }
    // The app gives out the numbers of deleted lines again after a restart, so
    // none may count as seen in advance.
    const newest = lines.at(-1)?.id ?? 0;
    const progress = load<Record<string, Progress>>(KEY, {});
    for (const [key, { place, seen }] of Object.entries(progress)) {
      progress[key] = { place, seen: Math.min(seen, newest) };
    }
    this.#progress = progress;
  }

  #save() {
    if (!this.#timer) return;
    clearTimeout(this.#timer);
    this.#timer = 0;
    save(KEY, this.#progress);
  }
}

export const places = new Places();
