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

| What works                                | Windows | Linux                     |
| ----------------------------------------- | ------- | ------------------------- |
| Text, pictures and sound from game mods   | yes     | yes                       |
| Grabbing text from the screen             | yes     | [Hyprland](#linux) only   |

## Install on Windows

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

## Install on Linux

You need a 64-bit system with [PipeWire](https://pipewire.org), which most current
distributions have, and the Opus library (`opus` or `libopus0`).

1. Download `typewriter-linux.tar.gz` from the
   [latest release](https://github.com/adxria/typewriter/releases/latest) and extract
   it, or [build typewriter yourself](#build).
2. Run these in the extracted folder, so that typewriter appears among your programs:

   ```
   install -D typewriter ~/.local/bin/typewriter
   install -Dm644 typewriter.desktop ~/.local/share/applications/typewriter.desktop
   install -Dm644 typewriter.png ~/.local/share/icons/hicolor/64x64/apps/typewriter.png
   sed -i "s|^Exec=|&$HOME/.local/bin/|" ~/.local/share/applications/typewriter.desktop
   ```

3. To grab text from the screen, download
   [Screen AI](https://chrome-infra-packages.appspot.com/dl/chromium/third_party/screen-ai/linux/+/latest)
   (96 MB), which recognizes the text. It comes from Google's server for Chromium and is
   not part of typewriter. Create the folder `~/.local/share/typewriter/screen-ai`, open
   the zip file and copy everything from its `resources` folder into it, so that
   `libchromescreenai.so` is directly inside `screen-ai`.
4. Start typewriter. Its icon appears in the tray. If your desktop has none, start
   typewriter again to open the page.

Windows games that run with Proton or Wine work with the same mods. The page of each mod
says how to install it. There are some limits:

- Grabbing text needs [Hyprland](#linux). Other desktops only get text from mods.
- Games that use Wayland directly, for example with `PROTON_ENABLE_WAYLAND`, get no
  pictures yet.
- Steam from Flatpak is not supported yet. Its games may send only text.
- If a game plays several sounds separately, only the first one is saved.
- If you mute a game in the volume settings of your desktop, its subtitles are saved
  without sound.

Settings are in `~/.config/typewriter`, and saved text is in
`~/.local/share/typewriter`. To keep your text from Windows, copy `history.jsonl` and
the `media` folder from `%LOCALAPPDATA%\typewriter` to the second one.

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

### Windows

The game must run in a window or in borderless mode, not in exclusive fullscreen.

### Linux

With Hyprland 0.57 or newer, typewriter notices Alt+Q by itself, and you can change it on
the page. If Hyprland already uses a shortcut for something else, typewriter tells you.

You can also choose the key in the settings of Hyprland, for example if your version is
older. Turn off the shortcut on the page then, and let the key run `typewriter grab`:

```lua
hl.bind("ALT + Q", hl.dsp.exec_cmd("typewriter grab"))
```

Use the whole path, such as `~/.local/bin/typewriter`, if Hyprland does not find it. The
picture that is saved with the text shows the whole monitor, because Wayland does not say
where the window of the game is.

## Game mods

Mods can send text directly from a game, without recognition mistakes. Existing
ones are in [typewriter-mods](https://github.com/adxria/typewriter-mods). To
write your own, see [Sending text from a game mod](docs/mod-api.md).

## Privacy

Nothing leaves your computer unless you click a link next to a text, which opens
that website with the text. Other computers and websites cannot open the page.

## Build

You need [Rust](https://rustup.rs) and [Node.js](https://nodejs.org). The page is
part of the program, so build it first. On Linux you also need Clang and the files for
developers of PipeWire, Opus and xkbcommon:

| Distribution   | Command                                                                               |
| -------------- | ------------------------------------------------------------------------------------- |
| Arch           | `sudo pacman -S --needed clang pkgconf libpipewire opus libxkbcommon`                 |
| Debian, Ubuntu | `sudo apt install clang pkg-config libpipewire-0.3-dev libopus-dev libxkbcommon-dev`  |

```
cd ui
npm ci
npm run build
cd ..
cargo build --release
```

Everything that depends on the system is in `src/platform`, with one folder for Windows
and one for Linux. The rest of the code is the same for both.

## License

[MIT](LICENSE). Screen AI belongs to Google, has its own license and was made for
Chrome, so a future version may stop working here. The logo is set in Special
Elite by Astigmatic (Apache License 2.0).
