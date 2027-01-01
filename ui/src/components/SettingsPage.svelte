<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { app, nameOf, NO_SHORTCUT, UNCATEGORIZED, type Link, type Settings } from "../lib/app.svelte";
  import { cleanName } from "../lib/text";
  import Choice from "./Choice.svelte";
  import Icon from "./Icon.svelte";

  const settings = $derived(app.settings);

  // They may have been changed in the menu of the app or in the file.
  onMount(() => void app.loadSettings());

  /** What went wrong, by setting. */
  let problems = $state<Partial<Record<keyof Settings, string>>>({});
  /** The setting that was saved last. */
  let saved = $state<keyof Settings | null>(null);
  let timer = 0;

  async function change<Name extends keyof Settings>(name: Name, value: Settings[Name]): Promise<boolean> {
    const problem = await app.changeSettings({ [name]: value });
    problems[name] = problem ? `Could not save this: ${problem}` : "";
    clearTimeout(timer);
    saved = problem ? null : name;
    timer = setTimeout(() => (saved = null), 2000);
    return !problem;
  }

  // ---- Shortcut ----

  /** Identifies the current recording, or null if there is none. */
  let recording = $state.raw<object | null>(null);
  const isOff = $derived(settings.shortcut === NO_SHORTCUT);

  /** The user may choose any shortcut, but should know what it does. */
  const warning = $derived.by(() => {
    const keys = settings.shortcut.split("+");
    const key = keys.at(-1)!;
    if (key.startsWith("Mouse")) return "Some games will still notice this mouse button too.";
    const hasModifier = ["Ctrl", "Alt", "Win"].some((name) => keys.includes(name));
    const isRarelyUsed = /^(|none|F\d+|Key\d+|PrintScreen|Pause|Insert|ScrollLock|Menu)$/.test(key);
    if (hasModifier || isRarelyUsed) return "";
    return `While typewriter is running, you cannot type with ${settings.shortcut} in other programs. Add Ctrl, Alt or Win to avoid that.`;
  });

  /** Browsers do not see every key, so the app listens for the shortcut. */
  async function record() {
    const current = {};
    recording = current;
    const response = await fetch("/api/shortcut", { method: "POST" }).catch(() => null);
    if (recording !== current) return;
    if (response?.status === 200) await change("shortcut", await response.json());
    recording = null;
  }

  function stopRecording() {
    if (!recording) return;
    recording = null;
    fetch("/api/shortcut", { method: "DELETE", keepalive: true }).catch(() => {});
  }

  /** The app only takes the keys while the user is looking at the button. */
  function leaveRecording() {
    if (!app.recordingTakesFocus) stopRecording();
  }

  // ---- Category ----

  let isNaming = $state(false);
  let newName = $state("");

  async function chooseCategory(select: HTMLSelectElement) {
    isNaming = select.value === "new";
    // Any name is possible, so the values are JSON to tell them from "new".
    if (isNaming || (await change("category", JSON.parse(select.value)))) return;
    select.value = JSON.stringify(settings.category);
  }

  async function createCategory(event: SubmitEvent) {
    event.preventDefault();
    if (await change("category", cleanName(newName))) {
      isNaming = false;
      newName = "";
    }
  }

  // ---- Links ----

  let links = $state<Link[]>([]);
  /** The saved links and the ones that are being saved, as JSON. */
  let known = "";
  let sent = "";

  // Links that were changed in the file replace these.
  $effect.pre(() => {
    const saved = JSON.stringify(settings.links);
    if (saved !== known && saved !== sent) {
      links = JSON.parse(saved);
      sent = "";
    }
    known = saved;
  });

  /** Links are saved as soon as all of them are complete. */
  function saveLinks() {
    const complete = links
      .map(({ name, url }) => ({ name: name.trim(), url: url.trim() }))
      .filter(({ name, url }) => name || url);
    if (complete.some(({ name, url }) => !name || !/^https?:\/\/./.test(url))) {
      problems.links = "Not saved yet. Each link needs a name and an address that starts with https://";
      return;
    }
    sent = JSON.stringify(complete);
    if (sent === known) problems.links = "";
    else change("links", complete);
  }

  // ---- Port ----

  let port = $state(untrack(() => app.settings.port));
</script>

{#snippet status(name: keyof Settings)}
  <span class="saved" role="status">{saved === name ? "Saved" : ""}</span>
{/snippet}

{#snippet problem(name: keyof Settings)}
  {#if problems[name]}<p class="problem" role="alert">{problems[name]}</p>{/if}
{/snippet}

<main>
  <div class="page">
    {#if app.canGrab}
      <section>
        <h2>Grabbing text</h2>

        <div class="setting">
          <div>
            <h3>Shortcut {@render status("shortcut")}</h3>
            <p>Freezes the screen so that you can drag a box over some text.</p>
            {#if !app.hasShortcut}
              <p>
                This desktop does not let typewriter notice a shortcut. In the settings of the desktop, let a key of
                your choice run <code>typewriter grab</code>.
              </p>
            {:else if warning && !recording}<p class="problem">{warning}</p>{/if}
            {@render problem("shortcut")}
          </div>
          {#if app.hasShortcut}
            <div class="control">
              {#if recording}
                <span class="hint">Press keys or a mouse button…</span>
              {:else if isOff}
                <span class="hint">Turned off</span>
              {:else}
                <span class="keys">{#each settings.shortcut.split("+") as key}<kbd>{key}</kbd>{/each}</span>
              {/if}
              <button class="button" onclick={() => (recording ? stopRecording() : record())} onblur={leaveRecording}>
                {recording ? "Cancel" : "Change"}
              </button>
              {#if !isOff && !recording}
                <button class="button" onclick={() => change("shortcut", NO_SHORTCUT)}>Turn off</button>
              {/if}
            </div>
          {/if}
        </div>

        <div class="setting">
          <div>
            <h3>Send text to {@render status("output")}</h3>
            <p>Only text on the page is saved. Text from game mods always goes there.</p>
            {@render problem("output")}
          </div>
          <Choice
            name="output"
            label="Send text to"
            options={[
              ["both", "Both"],
              ["page", "Page"],
              ["clipboard", "Clipboard"],
            ]}
            value={settings.output}
            onchange={(output) => change("output", output)}
          />
        </div>

        {#if settings.output !== "clipboard"}
          <div class="setting">
            <div>
              <h3><label for="category">Category</label> {@render status("category")}</h3>
              <p>Where grabbed text goes on the page. Named after an installed Steam game, it gets the cover of the game.</p>
              {@render problem("category")}
            </div>
            <div class="control">
              {#if isNaming}
                <form onsubmit={createCategory}>
                  <!-- svelte-ignore a11y_autofocus -->
                  <input bind:value={newName} placeholder="Name of the game" aria-label="Name" autofocus required />
                  <button class="button main">Create</button>
                  <button type="button" class="icon" title="Cancel" onclick={() => (isNaming = false)}>
                    <Icon name="close" />
                  </button>
                </form>
              {:else}
                <select
                  id="category"
                  value={JSON.stringify(settings.category)}
                  onchange={(event) => chooseCategory(event.currentTarget)}
                >
                  {#each [UNCATEGORIZED, ...app.names] as name}
                    <option value={JSON.stringify(name)}>{nameOf(name)}</option>
                  {/each}
                  <option value="new">New category…</option>
                </select>
              {/if}
            </div>
          </div>
        {/if}

        <div class="setting">
          <div>
            <h3>Language {@render status("language")}</h3>
            <p>For Japanese, typical recognition mistakes are fixed and furigana is left out.</p>
            {@render problem("language")}
          </div>
          <Choice
            name="language"
            label="Language"
            options={[
              ["ja", "Japanese"],
              ["other", "Other"],
            ]}
            value={settings.language}
            onchange={(language) => change("language", language)}
          />
        </div>
      </section>
    {/if}

    <section>
      <h2>Pictures</h2>
      <div class="setting">
        <div>
          <h3>Save pictures of the game {@render status("pictures")}</h3>
          <p>
            {#if app.canGrab}
              One with each text that you grab for the page, and with subtitles if the game mod supports it.
            {:else}
              One with each subtitle, if the game mod supports it.
            {/if}
            Pictures that are already saved stay when you turn this off.
          </p>
          {@render problem("pictures")}
        </div>
        <Choice
          name="pictures"
          label="Save pictures of the game"
          options={[
            ["on", "On"],
            ["off", "Off"],
          ]}
          value={settings.pictures ? "on" : "off"}
          onchange={(pictures) => change("pictures", pictures === "on")}
        />
      </div>
    </section>

    <section>
      <h2>Links {@render status("links")}</h2>
      <p>You find these in the menu of each text. <code>{"{text}"}</code> in the address becomes the text.</p>
      <div class="links">
        {#each links as link, index}
          <div class="link">
            <input bind:value={link.name} onchange={saveLinks} placeholder="Name" aria-label="Name" />
            <input
              bind:value={link.url}
              onchange={saveLinks}
              placeholder="https://example.com/?q=&#123;text&#125;"
              aria-label="Address"
            />
            <button
              class="icon"
              title="Remove this link"
              onclick={() => {
                links.splice(index, 1);
                saveLinks();
              }}
            >
              <Icon name="close" />
            </button>
          </div>
        {/each}
      </div>
      {@render problem("links")}
      <button class="button" onclick={() => links.push({ name: "", url: "" })}>Add a link</button>
    </section>

    <section>
      <h2>Connection</h2>
      <div class="setting">
        <div>
          <h3><label for="port">Port</label></h3>
          <p>
            The number in the address of this page. Game mods need the same one. After a change, the page forgets where
            you stopped reading.
          </p>
          {@render problem("port")}
        </div>
        <form
          class="control"
          onsubmit={(event) => {
            event.preventDefault();
            change("port", port);
          }}
        >
          <input type="number" id="port" min="1024" max="65535" bind:value={port} required />
          {#if port !== settings.port}<button class="button main">Change</button>{/if}
        </form>
      </div>
    </section>
  </div>
</main>

<style>
  h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 600;
  }

  p {
    max-width: 29rem;
    margin: 0.2rem 0 0;
    color: var(--soft);
    text-wrap: balance;
  }

  section > p {
    max-width: none;
  }

  .problem {
    color: var(--problem);
  }

  .saved {
    margin-left: 0.6rem;
    color: var(--soft);
    font-size: 0.9375rem;
    font-weight: 400;
  }

  .setting {
    padding: 1.4rem 0;
  }

  .control,
  form {
    display: flex;
    flex: none;
    gap: 0.5rem;
    align-items: center;
  }

  .keys {
    display: flex;
    gap: 0.35rem;
    margin-right: 0.75rem;
  }

  kbd {
    min-width: 2.5rem;
    padding: 0.35rem 0.7rem;
    border: 1px solid var(--edge);
    border-bottom-width: 3px;
    border-radius: 0.45rem;
    font: inherit;
    text-align: center;
  }

  .hint {
    margin-right: 0.75rem;
    color: var(--soft);
  }

  select {
    width: 17rem;
  }

  #port {
    width: 7.5rem;
  }

  .links {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.6rem;
    margin: 1.5rem 0 1rem;
  }

  .link {
    display: flex;
    gap: 0.6rem;
  }

  .link input {
    flex: 0 1 11rem;
  }

  .link input + input {
    flex: 1;
    color: var(--soft);
  }

  section > .problem {
    margin-bottom: 1rem;
  }
</style>
