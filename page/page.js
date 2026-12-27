// Text from games is only ever set with textContent, never as HTML.

/** Only this many lines are on the page at first, so that it stays fast. */
const PAGE_SIZE = 200;

/** After a longer break, new text starts a new session. */
const SESSION_BREAK = 2 * 60 * 60 * 1000;

const NO_SHORTCUT = "none";

/** The category of text without one. */
const UNCATEGORIZED = "";


const $ = (id) => document.getElementById(id);
const list = $("lines");
const day = new Intl.DateTimeFormat(undefined, { dateStyle: "full", timeStyle: "short" });
const shortDay = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
const clock = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });

let settings = { shortcut: "", language: "other", category: UNCATEGORIZED, links: [] };
/** All lines by id, oldest first. */
let lines = new Map();
/** What is on the page: elements by line or session id. */
let elements = new Map();
/** The cards on the main page by category. */
const cards = new Map();
let limit = PAGE_SIZE;
let hiddenLabels = new Set(JSON.parse(localStorage.getItem("hiddenLabels") ?? "[]"));

let joined = localStorage.getItem("joined") === "true";

// ---- Changes from the app ----

/** Returns whether it worked. */
async function loadSettings() {
  const response = await fetch("/api/settings").catch(() => null);
  // The notice about the missing app appears as soon as connecting fails.
  if (!response) return false;
  if (response.ok) {
    settings = await response.json();
  } else {
    showMessage(`Could not read the settings: ${await response.text()}`);
  }
  return response.ok;
}

// Browsers only allow a few connections to the same address, and each connected
// tab uses one all the time. So only the tab that was used last is connected.
const otherTabs = new BroadcastChannel("typewriter");
/** The connection, or null while another tab is connected. */
let events = null;
let retryTimer;

function connect() {
  disconnect();
  otherTabs.postMessage("connected");
  events = new EventSource("/api/events");
  // The settings may be different after the app was started again.
  events.onopen = () => loadSettings().then(render);
  events.onmessage = ({ data }) => {
    $("notice").hidden = true;
    receive(JSON.parse(data));
  };
  events.onerror = ({ target }) => {
    showNotice("typewriter is not running. This page connects again as soon as you start it.");
    // Browsers do not always try again by themselves.
    if (target.readyState === EventSource.CLOSED) {
      retryTimer = setTimeout(connect, 2000);
    }
  };
}

function disconnect() {
  clearTimeout(retryTimer);
  events?.close();
  events = null;
}

function connectIfUsed() {
  if (!events && !document.hidden) connect();
}

function showNotice(text) {
  $("notice").textContent = text;
  $("notice").hidden = false;
}

function receive(event) {
  const wasAtEnd = isAtEnd();
  switch (event.type) {
    case "all":
      lines = new Map(event.lines.map((line) => [line.id, line]));
      break;
    case "add":
      lines.set(event.line.id, event.line);
      // The user has just asked for this text, so no filter may hide it.
      if (event.grabbed) {
        if (hiddenLabels.delete("")) saveHiddenLabels();
        showCategory(categoryOf(event.line));
      }
      // Do not remove old lines while the user is reading them.
      limit = wasAtEnd ? PAGE_SIZE : limit + 1;
      break;
    case "change":
      event.lines.forEach((line) => lines.set(line.id, line));
      lines = new Map([...lines].sort(([a], [b]) => a - b));
      break;
    case "delete":
      event.ids.forEach((id) => lines.delete(id));
      break;
  }
  render();

  if (event.type === "add" && !isHome() && !isInShownCategory(event.line)) {
    $("newest").hidden = false;
  }
  // Text that a filter hides must not move the page.
  const isAdded = event.type === "add" && elements.has(event.line.id);
  if (isAdded || event.type === "all") {
    const isEditing = list.querySelector("textarea") !== null;
    if ((wasAtEnd || event.grabbed) && !isEditing) {
      showNewest();
    } else if (isAdded && !isAtEnd()) {
      $("newest").hidden = false;
    }
  }
}

// ---- Drawing ----

function render() {
  const sessions = findSessions();
  renderHeader();
  renderHome();
  renderLabels();
  const visible = visibleLines();
  const shown = visible.slice(-limit);

  const old = elements;
  elements = new Map();
  let next = list.firstChild;
  const place = (key, create, version) => {
    let element = old.get(key);
    const isEditing = element?.querySelector("textarea");
    if (!element || (element.version !== version && !isEditing)) {
      const replacement = create();
      replacement.version = version;
      if (element) {
        if (next === element) next = replacement;
        element.replaceWith(replacement);
      }
      element = replacement;
    }
    elements.set(key, element);
    // Elements that are already in place are not touched, which keeps
    // selections and dictionary popups alive.
    if (element === next) {
      next = next.nextSibling;
    } else {
      list.insertBefore(element, next);
    }
  };

  let session = null;
  for (const line of shown) {
    if (sessions.get(line.id) !== session) {
      session = sessions.get(line.id);
      const { id, time } = session;
      place(`session ${id}`, () => createHeading(time, id));
    }
    const version = JSON.stringify([line, settings.language, settings.links, joined]);
    place(line.id, () => createLine(line), version);
  }
  for (const [key, element] of old) {
    if (!elements.has(key)) element.remove();
  }

  $("older").hidden = shown.length === visible.length;
  $("empty").hidden = isHome() ? lines.size > 0 : shown.length > 0;
  $("empty").textContent = whyEmpty();
}

function whyEmpty() {
  if (linesInCategory().length) return "All text is hidden. Click a label above to show it.";
  if (!isHome()) return "There is no text in this category.";
  if (settings.shortcut === NO_SHORTCUT) {
    return "Nothing here yet. The shortcut is turned off in the settings.";
  }
  return `Nothing here yet. Press ${settings.shortcut} in a game and drag a box over some text.`;
}

/** Finds out which session each line belongs to. */
function findSessions() {
  const sessions = new Map();
  let session = null;
  let last = 0;
  for (const line of linesInCategory()) {
    if (!session || line.time - last > SESSION_BREAK) {
      session = { id: line.id, time: line.time };
    }
    last = line.time;
    sessions.set(line.id, session);
  }
  return sessions;
}

/** Every label that is used, with "" for lines without one. */
function findLabels() {
  const labels = [...new Set(linesInCategory().map((line) => line.label ?? ""))].sort();
  // Without any labels there is nothing to filter.
  return labels.join() === "" ? [] : labels;
}

function visibleLines() {
  const hidden = new Set(findLabels().filter((label) => hiddenLabels.has(label)));
  return linesInCategory().filter((line) => !hidden.has(line.label ?? ""));
}

/** Shows one button per label. */
function renderLabels() {
  const labels = findLabels();
  const version = JSON.stringify(labels.map((label) => [label, hiddenLabels.has(label)]));
  if ($("labels").version === version) return;
  const buttons = labels.map((label) => {
    const button = document.createElement("button");
    button.textContent = label || "no label";
    button.ariaPressed = !hiddenLabels.has(label);
    button.onclick = () => {
      if (!hiddenLabels.delete(label)) hiddenLabels.add(label);
      saveHiddenLabels();
      render();
      showNewest();
    };
    return button;
  });
  const focused = [...$("labels").children].indexOf(document.activeElement);
  $("labels").version = version;
  $("labels").replaceChildren(...buttons);
  buttons[focused]?.focus();
}

function createHeading(time, id) {
  const heading = $("session").content.firstElementChild.cloneNode(true);
  heading.querySelector("time").textContent = day.format(time);
  /** Without the lines that a filter hides. */
  const ids = () => {
    const sessions = findSessions();
    return visibleLines()
      .map((line) => line.id)
      .filter((line) => sessions.get(line).id === id);
  };
  heading.querySelector("[data-action=move]").onclick = async () => {
    const category = shownCategory();
    const name = await askCategory("Move to a category", category);
    if (name !== null && name !== category) move(ids(), name, category);
  };
  heading.querySelector("[data-action=delete]").onclick = () => remove(ids());
  return heading;
}

function createLine(line) {
  const article = $("line").content.firstElementChild.cloneNode(true);
  const text = article.querySelector(".text");
  if (settings.language === "ja") text.lang = "ja";
  showText(text, line.text);
  article.querySelector(".label").textContent = line.label ?? "";
  article.querySelector("time").textContent = clock.format(line.time);

  const plain = joined ? joinLines(line.text) : line.text;
  article.querySelector(".links").append(
    ...settings.links.map(({ name, url }) => {
      const link = document.createElement("a");
      link.textContent = name;
      link.href = url.replaceAll("{text}", () => encodeURIComponent(plain));
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      return link;
    }),
  );

  const actions = {
    copy: async ({ target }) => {
      try {
        await navigator.clipboard.writeText(plain);
        target.textContent = "Copied";
      } catch {
        target.textContent = "Could not copy";
      }
      setTimeout(() => (target.textContent = "Copy"), 1500);
    },
    edit: () => edit(line, text),
    delete: () => remove([line.id]),
  };
  for (const button of article.querySelectorAll("button")) {
    button.onclick = actions[button.dataset.action];
  }
  return article;
}

/** Shows line breaks in a way that dictionaries do not notice. */
function showText(element, text) {
  const parts = text.split("\n");
  element.replaceChildren();
  parts.forEach((part, index) => {
    if (index > 0) {
      const lineBreak = document.createElement("span");
      lineBreak.className = "break";
      element.append(separator(parts[index - 1], part), lineBreak);
    }
    element.append(part);
  });
}

function joinLines(text) {
  return text.split("\n").reduce((before, after) => before + separator(before, after) + after);
}

/** Japanese and Chinese do not put spaces between words. */
function separator(before, after) {
  const noSpace = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\u3000-\u30ff\uff00-\uffef…―]/u;
  return noSpace.test(before.slice(-1)) || noSpace.test(after.slice(0, 1)) ? "" : " ";
}

// ---- Categories ----

function categoryOf(line) {
  return line.game ?? UNCATEGORIZED;
}

function nameOf(category) {
  return category || "Uncategorized";
}

/** The address says which category is shown, so that going back works. */
function addressOf(category) {
  return `#${new URLSearchParams({ category })}`;
}

/** Returns null on the main page, where the user chooses a category. */
function shownCategory() {
  return new URLSearchParams(location.hash.slice(1)).get("category");
}

function isHome() {
  return shownCategory() === null;
}

function isInShownCategory(line) {
  return categoryOf(line) === shownCategory();
}

function linesInCategory() {
  const shown = shownCategory();
  return [...lines.values()].filter((line) => categoryOf(line) === shown);
}

function showCategory(category) {
  if (category !== shownCategory()) location.hash = addressOf(category);
}

/** Every category with its number of texts and the time of the newest one. */
function findCategories() {
  // These may not have any text yet.
  const always = [UNCATEGORIZED, settings.category];
  const categories = new Map(always.map((category) => [category, { count: 0, last: 0 }]));
  for (const line of lines.values()) {
    const { count } = categories.get(categoryOf(line)) ?? { count: 0 };
    categories.set(categoryOf(line), { count: count + 1, last: line.time });
  }
  return categories;
}

/** Shows one card per category on the main page. */
function renderHome() {
  $("home").hidden = !isHome() || lines.size === 0;
  if ($("home").hidden) return;
  // The one that was used last comes first, but always after the uncategorized text.
  const position = ([category, { last }]) => (category === UNCATEGORIZED ? Infinity : last);
  const categories = [...findCategories()].sort((a, b) => position(b) - position(a));
  const version = JSON.stringify(categories);
  if ($("home").version === version) return;
  $("home").version = version;
  const shown = categories.map(([category, { count, last }]) => {
    // Cards are kept, so that their pictures do not flicker.
    if (!cards.has(category)) cards.set(category, createCard(category));
    const card = cards.get(category);
    const texts = count === 1 ? "1 text" : `${count} texts`;
    card.querySelector("span").textContent = last ? `${texts} · ${shortDay.format(last)}` : texts;
    return card;
  });
  $("home").replaceChildren(...shown);
}

function createCard(category) {
  const card = $("card").content.firstElementChild.cloneNode(true);
  const cover = card.querySelector(".cover");
  const name = nameOf(category);
  card.href = addressOf(category);
  card.title = name;
  card.querySelector("strong").textContent = name;
  cover.append(name);
  if (category === UNCATEGORIZED) {
    cover.classList.add("plain");
    return card;
  }
  const sum = [...category].reduce((sum, letter) => (sum * 31 + letter.codePointAt(0)) % 360, 0);
  // Similar names get very different colors.
  cover.style.setProperty("--hue", (sum * 137) % 360);
  // Without a cover, the picture stays hidden.
  const picture = cover.querySelector("img");
  picture.onload = () => (picture.hidden = false);
  picture.src = `/api/cover?game=${encodeURIComponent(category)}`;
  return card;
}

function renderHeader() {
  const title = isHome() ? "typewriter" : nameOf(shownCategory());
  $("title").textContent = title;
  document.title = title;
  $("back").hidden = isHome();
  $("join").parentElement.hidden = isHome();

  const target = settings.category;
  const names = [...findCategories().keys()].filter((name) => name !== UNCATEGORIZED).sort();
  const isClipboardOnly = settings.output === "clipboard";
  const version = JSON.stringify([names, target, isClipboardOnly]);
  if ($("target").version === version) return;
  $("target").version = version;

  $("target").disabled = isClipboardOnly;
  if (isClipboardOnly) {
    $("target").replaceChildren(new Option("Clipboard only"));
  } else {
    // Any name is possible, so the values are JSON to tell them from "new".
    const option = (category) => new Option(nameOf(category), JSON.stringify(category));
    const create = new Option("New category…", "new");
    $("target").replaceChildren(...[UNCATEGORIZED, ...names].map(option), create);
    $("target").value = JSON.stringify(target);
  }
  $("categories").replaceChildren(...names.map((name) => new Option(name)));
}

/** Returns the name that the user enters, or null if they cancel. */
function askCategory(title, name) {
  $("category-title").textContent = title;
  $("category-name").value = name;
  $("category").returnValue = "";
  $("category").showModal();
  $("category-name").select();
  return new Promise((resolve) => {
    $("category").onclose = () => {
      const isSaved = $("category").returnValue === "save";
      resolve(isSaved ? $("category-name").value.trim().replace(/\s+/g, " ") : null);
    };
  });
}

async function move(ids, category, before) {
  const error = await send("POST", "/api/move", { ids, game: category });
  if (error) {
    showMessage(`Could not move: ${error}`);
  } else {
    showMessage(`Moved to ${nameOf(category)}`, () => move(ids, before, category));
  }
}

addEventListener("hashchange", () => {
  limit = PAGE_SIZE;
  $("newest").hidden = true;
  render();
  showNewest();
});
$("target").onchange = async () => {
  const { value } = $("target");
  // Until it is saved, the old one is still used.
  $("target").value = JSON.stringify(settings.category);
  const category = value === "new" ? await askCategory("New category", "") : JSON.parse(value);
  // The other settings may have been changed in the menu of the app.
  if (category === null || !(await loadSettings())) return;
  const error = await changeSettings({ category });
  if (error) showMessage(`Could not choose the category: ${error}`);
};
$("cancel-category").onclick = () => $("category").close();

// ---- Scrolling ----

/** Whether the newest text can be seen. */
function isAtEnd() {
  const newest = list.lastElementChild;
  return !newest || newest.getBoundingClientRect().top < innerHeight;
}

function showNewest() {
  $("newest").hidden = true;
  const newest = list.lastElementChild;
  if (!newest) return;
  scrollTo(0, document.documentElement.scrollHeight);
  // Long text should start at the top instead.
  const header = document.querySelector("header").offsetHeight;
  if (newest.getBoundingClientRect().top < header) newest.scrollIntoView();
}

// ---- Changes by the user ----

async function send(method, path, body) {
  try {
    const response = await fetch(path, { method, body: JSON.stringify(body) });
    if (response.ok) return null;
    return await response.text();
  } catch {
    return "typewriter is not running";
  }
}

function edit(line, text) {
  if (text.querySelector("textarea")) return;
  const input = document.createElement("textarea");
  input.value = line.text;
  input.rows = line.text.split("\n").length;
  input.title = "Enter saves, Shift+Enter starts a new line, Esc cancels";
  text.replaceChildren(input);
  input.focus();

  let isDone = false;
  const finish = async (save) => {
    if (isDone) return;
    isDone = true;
    const value = input.value.trim();
    if (save && value && value !== line.text) {
      const error = await send("PUT", `/api/lines/${line.id}`, { text: value });
      if (error) {
        showMessage(`Could not save: ${error}`);
        isDone = false;
        return;
      }
      line = { ...line, text: value };
    }
    showText(text, line.text);
    if (save && !value) remove([line.id]);
    render();
  };
  input.onblur = () => finish(true);
  input.onkeydown = (event) => {
    // Enter also confirms a word while typing Japanese.
    if (event.isComposing) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      finish(true);
    } else if (event.key === "Escape") {
      finish(false);
    }
  };
}

async function remove(ids) {
  const error = await send("POST", "/api/delete", ids);
  if (error) {
    showMessage(`Could not delete: ${error}`);
  } else {
    showMessage(ids.length === 1 ? "Deleted" : `Deleted ${ids.length} texts`, async () => {
      const error = await send("POST", "/api/restore", ids);
      if (error) showMessage(`Could not undo: ${error}`);
    });
  }
}

let messageTimer;

function showMessage(text, undo) {
  const [label, button] = $("message").children;
  label.textContent = text;
  button.hidden = !undo;
  button.onclick = () => {
    $("message").hidden = true;
    undo();
  };
  $("message").hidden = false;
  clearTimeout(messageTimer);
  messageTimer = setTimeout(() => ($("message").hidden = true), 8000);
}

function saveHiddenLabels() {
  localStorage.setItem("hiddenLabels", JSON.stringify([...hiddenLabels]));
}

// ---- Settings ----

function addLinkRow({ name, url }) {
  const row = $("link-row").content.firstElementChild.cloneNode(true);
  row.querySelector("[name=name]").value = name;
  row.querySelector("[name=url]").value = url;
  row.querySelector("button").onclick = () => row.remove();
  $("link-rows").append(row);
  return row;
}

/** The shortcut that would be saved. */
let shortcut = "";
/** Identifies the current recording, or null if there is none. */
let recording = null;

function showShortcut() {
  $("shortcut").classList.toggle("listening", recording !== null);
  const isOff = shortcut === NO_SHORTCUT;
  $("shortcut").textContent = recording ? "Press the new shortcut…" : isOff ? "None" : shortcut;
  $("shortcut-off").disabled = isOff;
  $("shortcut-warning").textContent = recording ? "" : warning();
}

/** The user may choose any shortcut, but should know what it does. */
function warning() {
  const keys = shortcut.split("+");
  const key = keys.at(-1);
  if (key.startsWith("Mouse")) {
    return "Some games will still notice this mouse button too.";
  }
  const hasModifier = ["Ctrl", "Alt", "Win"].some((name) => keys.includes(name));
  const isRarelyUsed = /^(none|F\d+|Key\d+|PrintScreen|Pause|Insert|ScrollLock|Menu)$/.test(key);
  if (hasModifier || isRarelyUsed) return "";
  return `While typewriter is running, ${shortcut} will not work in other programs, so you cannot type with it. Add Ctrl, Alt or Win to avoid that.`;
}

/** Browsers do not see every key, so the app listens for the shortcut. */
async function recordShortcut() {
  const current = {};
  recording = current;
  showShortcut();
  const response = await fetch("/api/shortcut", { method: "POST" }).catch(() => null);
  if (recording !== current) return;
  if (response?.status === 200) shortcut = await response.json();
  recording = null;
  showShortcut();
}

function stopRecording() {
  if (!recording) return;
  recording = null;
  showShortcut();
  fetch("/api/shortcut", { method: "DELETE", keepalive: true }).catch(() => {});
}

async function openSettings() {
  // They may have been changed in the menu of the app or in the file.
  if ($("settings").open || !(await loadSettings())) return;
  shortcut = settings.shortcut;
  showShortcut();
  $("output").value = settings.output;
  $("language").value = settings.language;
  $("port").value = settings.port;
  $("link-rows").replaceChildren();
  settings.links.forEach(addLinkRow);
  $("settings-error").textContent = "";
  $("settings").showModal();
}

/** Returns what went wrong, or null. */
async function changeSettings(changed) {
  const error = await send("PUT", "/api/settings", { ...settings, ...changed });
  if (!error) {
    settings = { ...settings, ...changed };
    render();
  }
  return error;
}

async function saveSettings() {
  const error = await changeSettings({
    shortcut,
    output: $("output").value,
    language: $("language").value,
    port: $("port").valueAsNumber,
    links: [...$("link-rows").children].map((row) => ({
      name: row.querySelector("[name=name]").value.trim(),
      url: row.querySelector("[name=url]").value.trim(),
    })),
  });
  if (error) {
    $("settings-error").textContent = `Could not save: ${error}`;
    return;
  }
  $("settings").close();
  if (settings.port !== Number(location.port)) {
    // The page has moved to a new address.
    disconnect();
    location.port = settings.port;
  }
}

$("open-settings").onclick = openSettings;
$("shortcut").onclick = () => (recording ? stopRecording() : recordShortcut());
// The keys are only meant for the shortcut while the user is looking at it.
$("shortcut").onblur = stopRecording;
$("shortcut-off").onclick = () => {
  shortcut = NO_SHORTCUT;
  showShortcut();
};
$("add-link").onclick = () => addLinkRow({ name: "", url: "" }).querySelector("input").focus();
$("cancel-settings").onclick = () => $("settings").close();
$("settings").querySelector("form").onsubmit = (event) => {
  event.preventDefault();
  saveSettings();
};

// ---- Start ----

$("join").checked = joined;
document.body.classList.toggle("joined", joined);
$("join").onchange = () => {
  joined = $("join").checked;
  localStorage.setItem("joined", joined);
  document.body.classList.toggle("joined", joined);
  render();
};
$("older").onclick = () => {
  const { scrollHeight } = document.documentElement;
  const { scrollY } = window;
  limit += PAGE_SIZE;
  render();
  scrollTo(0, scrollY + document.documentElement.scrollHeight - scrollHeight);
};
$("newest").onclick = () => {
  const newest = [...lines.values()].at(-1);
  if (newest) showCategory(categoryOf(newest));
  showNewest();
};
addEventListener("scroll", () => {
  if ($("newest").hidden || !isAtEnd()) return;
  // The new text may be in another category.
  const newest = [...lines.values()].at(-1);
  $("newest").hidden = !newest || isInShownCategory(newest);
});
history.scrollRestoration = "manual";

otherTabs.onmessage = () => {
  disconnect();
  showNotice("This page is open in another tab. Click here to use this one.");
};
addEventListener("visibilitychange", connectIfUsed);
addEventListener("focus", connectIfUsed);
// The menu of the app can change where text goes.
addEventListener("focus", () => loadSettings().then(render));

await loadSettings();
connectIfUsed();
// The menu of the app opens this address.
if (location.hash === "#settings") {
  history.replaceState(null, "", "/");
  openSettings();
}
