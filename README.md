<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo-light.svg" alt="typewriter" width="320">
  </picture>
</h1>

Grab text from any game window and read it in your browser, where a dictionary
extension such as [Yomitan](https://yomitan.wiki) can explain every word.

Press a shortcut, drag a box over the text, and keep playing. The text appears
on a page on your own computer and is saved there. Text recognition works
offline.

It was made for learning Japanese with games. Japanese text gets extra care:
furigana is left out and typical recognition mistakes are fixed. Other languages
work too.

## Install

You need Windows 10 or 11 (64-bit).

1. Download `typewriter.exe` from the
   [latest release](https://github.com/adxria/typewriter/releases/latest) and put
   it anywhere you like. Windows may warn you, because the program is not signed.
2. Download
   [Screen AI](https://chrome-infra-packages.appspot.com/dl/chromium/third_party/screen-ai/windows-amd64/+/latest)
   (77 MB), which recognizes the text. It comes from Google's server for Chromium
   and is not part of typewriter.
3. Press Win+R, enter `%LOCALAPPDATA%` and create the folder
   `typewriter\screen-ai` there. Open the zip file and copy everything from its
   `resources` folder into it, so that `chrome_screen_ai.dll` is directly inside
   `screen-ai`.
4. Start `typewriter.exe`. Its icon appears near the clock.

To keep everything in one place instead, create a folder named `data` next to
`typewriter.exe` and put `screen-ai` in there. Settings and saved text are then
kept in `data` too.

## Use

- **Alt+Q** freezes the screen. Drag a box over the text to read it. Esc or a
  right-click cancels.
- **Click the icon** to open the page and choose a category. You can edit, copy
  and delete text there, or open it in a translator or a chat with an AI.
- **Read at your own pace.** New text never moves the page, and each category
  opens where you stopped reading.
- **Press A and D** to switch between the tabs of a game, such as subtitles and
  notes. Its mod decides which ones there are.
- **See and hear the scene again.** Text that you grab has a small picture of the
  game beside it. Subtitles from a mod can have one too, and a button that plays
  their sound. You can turn both off, and the page of the mod shows how much space
  they need.
- **Press /** to search, regardless of hiragana, katakana or character width.
- **Choose how the text looks**: its font, size, line spacing and line length, and
  whether it runs horizontally or vertically.
- **Choose in the settings** which category grabbed text goes to, for example one
  for each game. Text from a game mod goes to the category of its game by itself.
  A category with the name of an installed Steam game gets its cover.
- **Right-click the icon** to choose whether text goes to the page, the clipboard
  or both, and to open the settings, such as the shortcut and the language. They
  are on the page too.

The game must run in a window or in borderless mode, not in exclusive fullscreen.

## Game mods

Mods can send text directly from a game, without recognition mistakes. Existing
ones are in [typewriter-mods](https://github.com/adxria/typewriter-mods). To
write your own, see [Sending text from a game mod](docs/mod-api.md).

## Privacy

Nothing leaves your computer unless you click a link next to a text, which opens
that website with the text. Other computers and websites cannot open the page.

## Build

You need [Rust](https://rustup.rs) and [Node.js](https://nodejs.org). The page is
part of the program, so build it first.

```
cd ui
npm ci
npm run build
cd ..
cargo build --release
```

## License

[MIT](LICENSE). Screen AI belongs to Google, has its own license and was made for
Chrome, so a future version may stop working here. The logo is set in Special
Elite by Astigmatic (Apache License 2.0).
