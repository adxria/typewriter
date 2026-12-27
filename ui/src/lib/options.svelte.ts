import { load, save } from "./storage";

export const FONTS = {
  gothic: {
    label: "Gothic",
    family: '"Noto Sans JP", "Yu Gothic UI", "Yu Gothic", Meiryo, sans-serif',
  },
  mincho: {
    label: "Mincho",
    family: '"Noto Serif JP", "Yu Mincho", "BIZ UDPMincho", "MS PMincho", serif',
  },
  textbook: {
    label: "Textbook",
    family: '"UD Digi Kyokasho N-R", "UD Digi Kyokasho N", "Klee One", serif',
  },
  custom: { label: "Your own", family: "sans-serif" },
} as const;

/** How the text looks. Every browser remembers this by itself. */
export const options = $state(
  load("text", {
    font: "gothic" as keyof typeof FONTS,
    customFont: "",
    size: 26,
    leading: 1.6,
    /** How many characters fit in a row. */
    length: 32,
    isVertical: false,
    isJoined: false,
    isFocused: false,
    hasPictures: true,
  }),
);

export function saveOptions() {
  save("text", options);
}

export function fontFamily(font = options.font): string {
  const custom = font === "custom" && options.customFont.replace(/["\\;]/g, "").trim();
  return custom ? `"${custom}", ${FONTS.gothic.family}` : FONTS[font === "custom" ? "gothic" : font].family;
}
