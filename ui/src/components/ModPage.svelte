<script lang="ts">
  import { ALL, app } from "../lib/app.svelte";
  import { countPictures, countTexts, describeSize } from "../lib/text";
  import Choice from "./Choice.svelte";

  let { game }: { game: string } = $props();

  const listed = $derived(app.mods[game]?.listed ?? []);
  const old = $derived(app.oldTabs(game));

  const pictured = $derived(app.linesIn(game, ALL).filter(({ picture }) => picture));
  const pictureSize = $derived(pictured.reduce((sum, { picture = 0 }) => sum + picture, 0));
  const spoken = $derived(app.linesIn(game, ALL).filter(({ sound }) => sound));
  const soundSize = $derived(spoken.reduce((sum, { sound = 0 }) => sum + sound, 0));

  const count = (id: string) => countTexts(app.linesIn(game, id).length);

  async function changeSound(sound: boolean): Promise<boolean> {
    const error = await app.changeSettings({ sound });
    if (error) app.say(`Could not save this: ${error}`);
    return !error;
  }

  function move(event: SubmitEvent, id: string) {
    event.preventDefault();
    const target = String(new FormData(event.currentTarget as HTMLFormElement).get("target"));
    const ids = app.linesIn(game, id).map((line) => line.id);
    app.moveToTab(ids, game, target, id);
  }
</script>

{#snippet storage(size: number, count: string)}
  <p class="size"><strong>{describeSize(size)}</strong><span>{count}</span></p>
  <p>
    If you delete this, the texts stay. You can still undo it at first, so the space only becomes free when you start
    typewriter again.
  </p>
{/snippet}

<main>
  <div class="page">
    <section>
      <h2>Tabs</h2>
      <p>The mod for this game decides which tabs there are. It marks every text with the id of its tab.</p>
      <ul>
        {#each listed as { id, name } (id)}
          <li><strong>{name}</strong><code>{id}</code><span>{count(id)}</span></li>
        {:else}
          <li>The mod has no tabs.</li>
        {/each}
      </ul>
    </section>

    {#if old.length}
      <section>
        <h2>No longer used by the mod</h2>
        <p>These tabs disappear when they are empty. You can move their texts to another tab.</p>
        <ul>
          {#each old as { id, name } (id)}
            {const targets = $derived(app.targets(game, id))}
            <li>
              <strong>{name}</strong><code>{id}</code><span>{count(id)}</span>
              <!-- A tab with the same name is most likely the right one. -->
              <form onsubmit={(event) => move(event, id)}>
                <select name="target" required aria-label="Move the texts to">
                  <option value="" disabled selected={!targets.some((target) => target.name === name)}>Choose a tab</option>
                  {#each targets as target (target.id)}
                    <option value={target.id} selected={target.name === name}>{target.name}</option>
                  {/each}
                </select>
                <button class="button">Move</button>
              </form>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section>
      <h2>Pictures</h2>
      {#if pictured.length}
        {@render storage(pictureSize, countPictures(pictured.length))}
        <button class="button" onclick={() => app.removePictures(pictured.map(({ id }) => id))}>Delete all pictures</button>
      {:else}
        <p>There are no pictures of this game.</p>
      {/if}
    </section>

    <section>
      <h2>Sound</h2>
      <div class="setting">
        <p>
          Saves what you hear in the game with each spoken line, if the mod supports it. This applies to all your games.
          Sound that is already saved stays when you turn it off.
        </p>
        <Choice
          name="sound"
          label="Save the sound of spoken lines"
          options={[
            ["on", "On"],
            ["off", "Off"],
          ]}
          value={app.settings.sound ? "on" : "off"}
          onchange={(sound) => changeSound(sound === "on")}
        />
      </div>
      {#if spoken.length}
        {@render storage(soundSize, countTexts(spoken.length))}
        <button class="button" onclick={() => app.removeSounds(spoken.map(({ id }) => id))}>Delete all sound</button>
      {:else}
        <p>There is no sound of this game.</p>
      {/if}
    </section>

    {#if !app.linesIn(game, ALL).length}
      <section>
        <h2>Remove</h2>
        <p>There is no text from this game. You can remove it here. It comes back when you play with the mod again.</p>
        <button class="button" onclick={() => app.forget(game)}>Remove this game</button>
      </section>
    {/if}
  </div>
</main>

<style>
  p {
    margin: 0;
    color: var(--soft);
  }

  ul {
    margin: 1rem 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 11rem) minmax(0, 11rem) 1fr auto;
    gap: 0.5rem 1.5rem;
    align-items: center;
    min-height: 3.5rem;
    color: var(--soft);
  }

  strong {
    color: var(--ink);
    font-weight: 600;
  }

  strong,
  code {
    overflow-wrap: anywhere;
  }

  code {
    font: 0.9375rem Consolas, monospace;
  }

  .size {
    display: flex;
    gap: 0.75rem;
    align-items: baseline;
    margin-bottom: 0.5rem;
  }

  .size strong {
    font-size: 1.25rem;
  }

  .setting {
    margin-bottom: 1.5rem;
  }

  form {
    display: flex;
    gap: 0.5rem;
  }

  select {
    width: 12rem;
  }

  section > .button {
    margin-top: 1.25rem;
  }

  @media (max-width: 48rem) {
    li {
      grid-template-columns: 1fr 1fr auto;
    }

    form {
      grid-column: 1 / -1;
      margin-bottom: 1rem;
    }
  }
</style>
