<script lang="ts">
  import { Pencil, Trash2 } from "lucide";
  import { tick } from "svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import { memory } from "../../lib/api/endpoints";
  import type { MemoryLine } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { formatDate } from "../../lib/util/time";

  let { line, characters, onchanged }: { line: MemoryLine; characters: number; onchanged: () => void } = $props();

  const t = $derived(i18n.t.memory);
  /** Null while the line is only shown. */
  let draft = $state<string | null>(null);
  let busy = $state(false);
  let button = $state<HTMLButtonElement>();

  async function leave() {
    draft = null;
    await tick();
    button?.focus();
  }

  async function act(work: Promise<unknown>, done: string) {
    busy = true;
    try {
      await work;
      toasts.show(done);
      if (draft !== null) await leave();
      onchanged();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<li>
  {#if draft === null}
    <div class="grow">
      <p class="text">{line.text}</p>
      <p class="hint">
        {formatDate(line.updated_at)}{#if line.conversation_id}, <a href="#/c/{line.conversation_id}">{t.origin}</a>{/if}
      </p>
    </div>
    <button bind:this={button} class="icon-btn" type="button" aria-label={t.change(line.text)} title={t.edit} onclick={() => (draft = line.text)}>
      <Icon of={Pencil} size={16} />
    </button>
    <button
      class="icon-btn"
      type="button"
      aria-label={t.erase(line.text)}
      title={t.remove}
      disabled={busy}
      onclick={() => void act(memory.remove(line.id), t.erased)}><Icon of={Trash2} size={16} /></button
    >
  {:else}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void act(memory.change(line.id, draft?.trim() ?? ""), i18n.t.common.saved);
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="input"
        aria-label={t.text}
        bind:value={draft}
        maxlength={characters}
        required
        autofocus
        onkeydown={(event) => event.key === "Escape" && void leave()}
      />
      <button class="btn btn-main" type="submit" disabled={busy || !draft.trim()}>{i18n.t.common.save}</button>
      <button class="btn" type="button" onclick={() => void leave()}>{i18n.t.common.cancel}</button>
    </form>
  {/if}
</li>

<style>
  .text {
    overflow-wrap: anywhere;
  }
  form {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    gap: 8px;
  }
  .input {
    flex: 1 1 240px;
    min-width: 0;
  }
</style>
