<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Section from "../../components/ui/Section.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import Remember from "../../components/chat/Remember.svelte";
  import { memory as api } from "../../lib/api/endpoints";
  import type { MemoryPlace } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { saveBlob } from "../../lib/util/browser";
  import { formatDate } from "../../lib/util/time";
  import LineForm from "./LineForm.svelte";
  import MemoryRow from "./MemoryRow.svelte";

  const t = $derived(i18n.t.memory);
  void memory.load();
  let erasing = $state(false);

  /** Outside projects first, and always there once the memory is on. */
  function inOrder(places: readonly MemoryPlace[], on: boolean): MemoryPlace[] {
    const personal = places.find((place) => place.project_id === null);
    const others = places.filter((place) => place.project_id !== null);
    others.sort((a, b) => (a.project ?? "").localeCompare(b.project ?? ""));
    return [...(personal || on ? [personal ?? { project_id: null, project: null, lines: [], proposed: [] }] : []), ...others];
  }

  /** What was kept, as a text with the real values. */
  function save(places: readonly MemoryPlace[]) {
    const parts = places
      .filter((place) => place.lines.length)
      .map((place) => [place.project ?? t.personal, ...place.lines.map((line) => `- ${line.text} (${formatDate(line.updated_at)})`)].join("\n"));
    saveBlob(new Blob([`${parts.join("\n\n")}\n`], { type: "text/plain;charset=utf-8" }), t.fileName);
  }

  async function act(work: Promise<unknown>, done?: string) {
    try {
      await work;
      if (done) toasts.show(done);
    } catch (error) {
      toasts.fail(error);
    }
    await memory.load();
  }
</script>

<Page title={t.title} intro={t.intro}>
  <Async of={memory}>
    {#snippet children(book)}
      {#if book.allowed}
        <div class="stack">
          <Switch label={t.on} help={t.onHelp} checked={book.on} onchange={(on) => void act(memory.turn(on))} />
          {#if book.on}
            <p class="hint">{t.how}</p>
            <LineForm characters={book.limits.characters} onadded={() => void memory.load()} />
          {/if}
        </div>
      {:else}
        <Notice>{t.closedByAdmin}</Notice>
      {/if}

      {#if book.closed}
        <Notice>
          {t.closed(book.closed)}
          {#snippet action()}
            <button class="btn btn-small" type="button" onclick={() => void act(api.erase(true), t.erased)}>{t.eraseClosed}</button>
          {/snippet}
        </Notice>
      {/if}

      {#each inOrder(book.places, book.allowed && book.on) as place (place.project_id)}
        <Section title={place.project ?? t.personal} intro={place.project_id === null ? t.personalHelp : t.projectHelp}>
          {#if book.allowed && book.on && place.proposed.length}<Remember lines={place.proposed} />{/if}
          {#if place.lines.length}
            <div>
              <ul class="lines" role="list">
                {#each place.lines as line (line.id)}
                  <MemoryRow {line} characters={book.limits.characters} onchanged={() => void memory.load()} />
                {/each}
              </ul>
              <p class="hint room">{t.room(place.lines.length, book.limits.lines)}</p>
            </div>
          {:else}
            <p class="hint">{t.empty}</p>
          {/if}
        </Section>
      {/each}

      {#if book.places.length || book.closed}
        <div class="row">
          {#if book.places.some((place) => place.lines.length)}
            <button class="btn" type="button" onclick={() => save(inOrder(book.places, false))}>{t.download}</button>
          {/if}
          <button class="btn btn-danger" type="button" onclick={() => (erasing = true)}>{t.eraseAll}</button>
        </div>
      {/if}
    {/snippet}
  </Async>
</Page>

{#if erasing}
  <Confirm
    title={t.eraseConfirm}
    help={t.eraseHelp}
    action={t.eraseAll}
    onconfirm={async () => {
      await api.erase();
      await memory.load();
    }}
    onclose={() => (erasing = false)}
  />
{/if}

<style>
  .room {
    margin-top: 8px;
  }
</style>
