<script lang="ts">
  import { Star, Users } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { Project } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { projects as open } from "../../lib/state/projects.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { formatDate } from "../../lib/util/time";

  const t = $derived(i18n.t.projects);
  /** The shared list, read again each time the page opens. */
  const list = {
    get value() {
      return open.list ?? undefined;
    },
    get error() {
      return open.list ? null : open.error;
    },
    load: () => open.load(),
  };
  void open.load();
  let creating = $state(false);
  let name = $state("");
  let description = $state("");
  let busy = $state(false);

  /** Favourites first, then the most recent. */
  const sorted = (items: Project[]) =>
    [...items].sort((a, b) => Number(b.starred) - Number(a.starred) || b.updated_at - a.updated_at);

  async function create(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    try {
      const made = await projects.create({ name: name.trim(), description: description.trim() });
      // Its first conversation looks for it in this list.
      await open.load();
      router.go(`#/projects/${made.id}`);
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet rows(items: Project[])}
  <ul class="lines" role="list">
    {#each items as project (project.id)}
      <li>
        <div class="grow">
          <a class="name" href="#/projects/{project.id}">{project.name}</a>
          {#if project.description}<p class="hint">{project.description}</p>{/if}
        </div>
        {#if project.starred}<Icon of={Star} size={15} /><span class="sr-only">{i18n.t.nav.favorites}</span>{/if}
        {#if project.shared}<span class="tag"><Icon of={Users} size={13} />{t.shared}</span>{/if}
        {#if project.role !== "owner"}<span class="hint date">{project.owner}</span>{/if}
        <span class="hint date">{formatDate(project.updated_at)}</span>
      </li>
    {/each}
  </ul>
{/snippet}

<Page title={t.title} intro={t.intro}>
  {#snippet action()}
    <button class="btn btn-main" type="button" onclick={() => (creating = true)}>{t.create}</button>
  {/snippet}
  <Async of={list}>
    {#snippet children(items)}
      {@const archived = items.filter((project) => project.archived)}
      {#if items.length > archived.length}
        {@render rows(sorted(items.filter((project) => !project.archived)))}
      {:else}
        <p class="hint">{t.empty}</p>
      {/if}
      {#if archived.length}
        <details>
          <summary>{t.archived}</summary>
          {@render rows(archived)}
        </details>
      {/if}
    {/snippet}
  </Async>
</Page>

{#if creating}
  <Dialog title={t.create} onclose={() => (creating = false)}>
    <form class="stack" onsubmit={create}>
      <Field label={t.name}>
        {#snippet children(field)}
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" {...field} bind:value={name} placeholder={t.namePlaceholder} maxlength="80" required autofocus />
        {/snippet}
      </Field>
      <Field label={t.description} optional>
        {#snippet children(field)}<input class="input" {...field} bind:value={description} maxlength="500" />{/snippet}
      </Field>
      <button class="btn btn-main" type="submit" disabled={busy || !name.trim()}>{t.create}</button>
    </form>
  </Dialog>
{/if}

<style>
  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  summary {
    width: fit-content;
    padding: 10px 0;
    font-weight: 560;
    cursor: pointer;
  }
  @media (max-width: 560px) {
    .date {
      display: none;
    }
  }
</style>
