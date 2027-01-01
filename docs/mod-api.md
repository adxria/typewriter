# Sending text from a game mod

While typewriter is running, any program on the same computer can send it text.
The text is saved and appears on the page at once. The page does not have to be
open.

```
POST http://127.0.0.1:7373/api/lines
Content-Type: application/json

{"text": "鍵を拾った。", "tab": "item", "game": "RESIDENT EVIL 3"}
```

| Field     | Needed | Meaning                                                             |
| --------- | ------ | ------------------------------------------------------------------- |
| `text`    | yes    | The text. Use `\n` for line breaks.                                 |
| `tab`     | no     | The id of the tab that the text belongs to, see below.              |
| `game`    | no     | The name of the game, which is its category on the page.            |
| `process` | no     | The process id of the game, for a picture with the text, see below. |
| `sound`   | no     | `true` also saves the sound of the game, see below.                 |

The body must be JSON in UTF-8, up to 256 KB. The number 7373 can be changed in
the settings of typewriter, so let the user change it in your mod too.

| Answer | Meaning                                                             |
| ------ | ------------------------------------------------------------------- |
| 201    | Saved. The body is the saved text with its `id` and `time`.         |
| 400    | The JSON is wrong, has an unknown field, or the text is empty. The body says what is wrong. |
| 403    | The request came from a website.                                    |
| 413    | The text is too long.                                               |
| 500    | The text could not be saved.                                        |

If the connection is refused, typewriter is not running.

## Tabs

Every game has its own tabs on the page, such as subtitles and notes. Your mod
decides which ones there are. Send the whole list each time the game starts:

```
PUT http://127.0.0.1:7373/api/tabs
Content-Type: application/json

{
  "game": "RESIDENT EVIL 3",
  "tabs": [
    {"id": "subtitle", "name": "Subtitles"},
    {"id": "note", "name": "Notes"},
    {"id": "item", "name": "Items"}
  ]
}
```

The page shows the tabs in this order, between two of its own: All, and OCR for
text that the user has grabbed from the screen. Each text says with the `id` where
it belongs. Users only see the `name`.

The answer is 204, or 400 if something is wrong, such as two tabs with the same id
or name. The body says what it is.

typewriter keeps the list, so sending it again changes nothing. If typewriter is
not running yet, send the list before the first text that arrives.

To change the tabs in a new version of your mod, change the list:

- With a new order, a new name or another tab, saved texts stay in their tabs.
- If a tab is gone from the list, it stays on the page while it has texts. The page
  tells the user, who can move them to another tab.
- A new `id` makes it a different tab, so the same happens to the old one. Change
  only the `name` if you can.

If several kinds of text belong in one tab, send them with the same id.

Without a list, a tab appears for each `tab` that your texts name, and the page
shows the id as its name. Text without a `tab` is shown with the text that the user
has grabbed.

## Pictures

typewriter can save a picture of the game with a text, which helps to remember the
scene while reading later. Add the process id of the game to the text:

```json
{"text": "鍵を拾った。", "tab": "subtitle", "game": "RESIDENT EVIL 3", "process": 12345}
```

A mod that runs inside the game gets the number from `GetCurrentProcessId`. Your
mod does not send the picture itself: typewriter takes it from the largest window of
that process, about 0.2 seconds after the text has arrived. So send the text at the
moment when the game shows it.

This also works on Linux for a Windows game that runs with Proton or Wine. The number
from `GetCurrentProcessId` only has a meaning inside of Wine, so typewriter uses the
program that has sent the request instead. That means that the mod must run inside of
the game there. Programs for Linux send the normal process id of the game.

- The answer does not wait for the picture. The text is saved even if there is no
  picture, for example because the user has turned pictures off.
- Each picture needs roughly 0.1 MB. Ask for one only with texts that belong to a
  scene, such as subtitles, and not with notes or items.
- typewriter 0.2 and earlier do not know `process` and refuse the whole text with
  400. Tell your users that they need version 0.3 or later.

## Sound

typewriter can also save what the game plays while it shows a line, so that the user
can listen to it again. Add `sound` to the text, together with `process`:

```json
{"text": "助けて！", "tab": "subtitle", "game": "RESIDENT EVIL 3", "process": 12345, "sound": true}
```

Only your mod knows when the line is over. Say it with the `id` from the answer:

```
PUT http://127.0.0.1:7373/api/lines/42/sound
Content-Type: application/json

"ended"
```

| Body          | When to send it                                       |
| ------------- | ----------------------------------------------------- |
| `"paused"`    | The user has paused the game in the middle of a line. |
| `"continued"` | The game goes on after the pause.                     |
| `"ended"`     | The line is gone, or the next one has replaced it.    |

The answer is 204, or 400 if the body is something else.

- Send each of them at the moment when it happens. typewriter cuts the sound itself. It
  knows that games play a sound slightly after they show the text, and it leaves out
  pauses.
- Without `"ended"`, the sound is saved after a minute, or when the game is closed.
- Several lines can be on the screen at the same time.
- typewriter records only the sound of that process and the programs that it has
  started. The music of the game is part of it.
- A line needs roughly 12 KB per second. Ask for sound only with spoken lines.
- The answer to the text does not say whether there will be sound. The user may have
  turned it off, and silent lines have none. Send the rest anyway.
- typewriter 0.2 and earlier do not know `sound` either.

## Tips

- Always send the same `game`, because a different name is a different category.
- Send each text once, when it appears, and not on every frame.
- Send from a background thread, so that the game never waits.
- Remove color codes and similar marks from the text first.
- Requests are refused if they have an `Origin` header of another website or a
  `Host` header other than `127.0.0.1` or `localhost` with the port. Normal HTTP
  libraries do this right by themselves. In a game that is built on a browser,
  use the HTTP functions of Node instead of `fetch`.

## Try it

Save this as `text.json` in UTF-8:

```json
{"text": "助けて！\n誰か…", "tab": "Subtitles", "game": "Test"}
```

Then run this in the same folder:

```
curl.exe http://127.0.0.1:7373/api/lines --data-binary "@text.json"
```

On Linux, the program is called `curl`.
