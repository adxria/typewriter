import type { Line } from "./app.svelte";
import { load, save } from "./storage";

/** Where the user has stopped reading in a category. */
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

class Places {
  #progress = $state.raw<Record<string, Progress>>(load(KEY, {}));
  #timer = 0;

  constructor() {
    addEventListener("pagehide", () => this.#save());
  }

  place(category: string): Place | null {
    return this.#progress[category]?.place ?? null;
  }

  seen(category: string): number {
    return this.#progress[category]?.seen ?? 0;
  }

  set(category: string, place: Place | null, seen: number) {
    this.#progress = { ...this.#progress, [category]: { place, seen } };
    if (!this.#timer) this.#timer = setTimeout(() => this.#save(), SAVE_DELAY);
  }

  /** Text that was moved to a new category has been read as far as before. */
  inherit(category: string, before: string) {
    const old = this.#progress[before];
    if (old && !this.#progress[category]) this.set(category, old.place, old.seen);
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
    for (const [category, { place, seen }] of Object.entries(progress)) {
      progress[category] = { place, seen: Math.min(seen, newest) };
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
