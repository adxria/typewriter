/** A piece of text, and whether it is part of a search result. */
export interface Piece {
  text: string;
  isHit: boolean;
}

/** Japanese and Chinese do not put spaces between words. */
export function separator(before: string, after: string): string {
  const noSpace = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\u3000-\u30ff\uff00-\uffef…―]/u;
  return noSpace.test(before.slice(-1)) || noSpace.test(after.slice(0, 1)) ? "" : " ";
}

export function joinLines(text: string): string {
  return text.split("\n").reduce((before, after) => before + separator(before, after) + after);
}

/** Makes text comparable regardless of case, width, and hiragana or katakana. */
export function searchable(text: string): string {
  return text
    .normalize("NFKC")
    .toLowerCase()
    .replace(/\s/g, "")
    .replace(/[ァ-ヶ]/g, (kana) => String.fromCharCode(kana.charCodeAt(0) - 0x60));
}

export const countTexts = (count: number) => (count === 1 ? "1 text" : `${count} texts`);
export const countPictures = (count: number) => (count === 1 ? "1 picture" : `${count} pictures`);

/** Describes a size in the same units as Windows. */
export function describeSize(bytes: number): string {
  const units = ["KB", "MB", "GB"];
  let size = bytes / 1024;
  while (size >= 1000 && units.length > 1) {
    size /= 1024;
    units.shift();
  }
  return `${size.toLocaleString(undefined, { maximumSignificantDigits: size < 100 ? 2 : 3 })} ${units[0]}`;
}

/** Names of categories fit on one line. */
export const cleanName = (name: string) => name.trim().replace(/\s+/g, " ");

/** Finds where the search text is, as positions in the original text. */
function findHits(text: string, needle: string): [number, number][] {
  if (!needle) return [];
  let folded = "";
  const starts: number[] = [];
  const ends: number[] = [];
  // Marks such as the dots of ｶﾞ belong to the character before them.
  for (const { 0: character, index } of text.matchAll(/[^][ﾞﾟ\u3099\u309a\u0300-\u036f]*/gu)) {
    for (const unit of searchable(character).split("")) {
      folded += unit;
      starts.push(index);
      ends.push(index + character.length);
    }
  }
  const hits: [number, number][] = [];
  let position = folded.indexOf(needle);
  while (position >= 0) {
    hits.push([starts[position], ends[position + needle.length - 1]]);
    position = folded.indexOf(needle, position + needle.length);
  }
  return hits;
}

/** Splits text at its line breaks, and each of those lines at the search results. */
export function split(text: string, needle: string): Piece[][] {
  const hits = findHits(text, needle);
  let start = 0;
  return text.split("\n").map((line) => {
    const pieces: Piece[] = [];
    const end = start + line.length;
    let position = start;
    const add = (until: number, isHit: boolean) => {
      if (until > position) pieces.push({ text: text.slice(position, until), isHit });
      position = Math.max(position, until);
    };
    for (const [from, to] of hits) {
      if (to <= start || from >= end) continue;
      add(from, false);
      add(Math.min(to, end), true);
    }
    add(end, false);
    start = end + 1;
    return pieces;
  });
}
