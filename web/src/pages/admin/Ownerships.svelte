<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Section from "../../components/ui/Section.svelte";
  import { projects } from "../../lib/api/endpoints";
  import type { Ownership } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { formatDate } from "../../lib/util/time";
  import GiveProject from "../projects/GiveProject.svelte";

  /** Whose project is whose, without what they are about. */
  const t = $derived(i18n.t.projects);
  const list = new Resource(projects.all);
  let filter = $state("");
  let giving = $state.raw<Ownership | null>(null);
  const matches = (project: Ownership) => {
    const wanted = filter.trim().toLowerCase();
    return project.owner.toLowerCase().includes(wanted) || String(project.id) === wanted;
  };
</script>

<Section title={t.owners} intro={t.ownersIntro}>
  <Async of={list}>
    {#snippet children(all)}
      {#if all.length > 8}
        <input class="input" type="search" bind:value={filter} placeholder={t.ownersFilter} aria-label={t.ownersFilter} />
      {/if}
      {#if all.length}
        <ul class="lines" role="list">
          {#each all.filter(matches) as project (project.id)}
            <li>
              <div class="grow">
                <p class="name">{t.ownedBy(project.id, project.owner)}</p>
                <p class="hint">{t.ownedFacts(project.items, project.members, formatDate(project.updated_at))}</p>
              </div>
              <button class="btn btn-small" type="button" aria-label={t.giveNumber(project.id)} onclick={() => (giving = project)}>
                {t.giveShort}
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="hint">{t.ownersEmpty}</p>
      {/if}
    {/snippet}
  </Async>
</Section>

{#if giving}
  <GiveProject id={giving.id} owner={giving.owner} onclose={() => (giving = null)} ongiven={() => void list.load()} />
{/if}

<style>
  .name {
    font-weight: 560;
    overflow-wrap: anywhere;
  }
</style>
