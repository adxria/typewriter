# Sending text from a game mod

While typewriter is running, any program on the same computer can send it text.
The text is saved and appears on the page at once. The page does not have to be
open.

```
POST http://127.0.0.1:7373/api/lines
Content-Type: application/json

{"text": "鍵を拾った。", "label": "inventory", "game": "RESIDENT EVIL 3"}
```

| Field   | Needed | Meaning                                                               |
| ------- | ------ | --------------------------------------------------------------------- |
| `text`  | yes    | The text. Use `\n` for line breaks.                                   |
| `label` | no     | The kind of text, such as `cutscene`. The page can hide labels.       |
| `game`  | no     | The name of the game, which is its category on the page.              |

The body must be JSON in UTF-8, up to 256 KB. The number 7373 can be changed in
the settings of typewriter, so let the user change it in your mod too.

| Answer | Meaning                                                             |
| ------ | ------------------------------------------------------------------- |
| 201    | Saved. The body is the saved text with its `id` and `time`.         |
| 400    | The JSON is wrong or the text is empty. The body says what is wrong. |
| 403    | The request came from a website.                                    |
| 413    | The text is too long.                                               |
| 500    | The text could not be saved.                                        |

If the connection is refused, typewriter is not running.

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
{"text": "助けて！\n誰か…", "label": "cutscene"}
```

Then run this in the same folder:

```
curl.exe http://127.0.0.1:7373/api/lines --data-binary "@text.json"
```
