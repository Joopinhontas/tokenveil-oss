<script lang="ts">
  import { memory } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  /** A line that the person writes here themselves. */
  let { characters, onadded }: { characters: number; onadded: () => void } = $props();

  const t = $derived(i18n.t.memory);
  const open = $derived(projects.list?.filter((project) => !project.archived) ?? []);
  let text = $state("");
  let place = $state("");
  let busy = $state(false);

  async function add(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    try {
      await memory.add(text.trim(), Number(place) || null);
      text = "";
      onadded();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

<form onsubmit={add}>
  <input class="input text" aria-label={t.text} placeholder={t.placeholder} bind:value={text} maxlength={characters} required />
  {#if open.length}
    <select class="input place" aria-label={t.place} bind:value={place}>
      <option value="">{t.personal}</option>
      {#each open as project (project.id)}<option value={String(project.id)}>{project.name}</option>{/each}
    </select>
  {/if}
  <button class="btn" type="submit" disabled={busy || !text.trim()}>{t.add}</button>
</form>

<style>
  form {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .text {
    flex: 1 1 260px;
    min-width: 0;
  }
  .place {
    flex: 0 1 200px;
    min-width: 0;
  }
</style>
