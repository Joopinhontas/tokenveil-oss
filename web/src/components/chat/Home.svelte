<script lang="ts">
  import { FolderOpen } from "lucide";
  import type { Snippet } from "svelte";
  import type { Project } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { ComposerState } from "../../lib/state/composer.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { view } from "../../lib/state/view.svelte";
  import { align } from "../../lib/tokens/align";
  import Icon from "../ui/Icon.svelte";
  import { plain } from "./plain";
  import ViewSwitch from "./ViewSwitch.svelte";

  /** First screen: the product explains itself with one sentence that can be turned over. */
  let {
    draft,
    composer,
    project,
  }: {
    draft: ComposerState;
    /** On a wide screen, the field sits under the title. On a phone it stays at the bottom, near the thumb. */
    composer?: Snippet | undefined;
    /** The project the conversation will be placed in. */
    project?: Project | undefined;
  } = $props();

  const t = $derived(i18n.t.home);
  const segments = $derived(align(t.sampleMasked, t.sample) ?? []);
  const missing = $derived(session.catalogLoaded && !session.choice && !session.catalog.length);
</script>

<div class="home" class:together={composer}>
  {#if project}
    <p class="project"><Icon of={FolderOpen} size={15} /><a href="#/projects/{project.id}">{i18n.t.projects.inProject(project.name)}</a></p>
  {/if}
  <h1>{t.title}</h1>
  <p class="subtitle">{t.subtitle}</p>

  {#if composer}
    <div class="field">{@render composer()}</div>
  {/if}

  {#if missing}
    <div class="missing">
      <h2>{t.noModelTitle}</h2>
      {#if session.canConnectAccounts}
        <p>{t.noModelPersonal}</p>
        <a class="btn btn-main" href="#/settings/models">{t.noModelPersonalAction}</a>
      {:else if session.isAdmin}
        <p>{t.noModelAdmin}</p>
        <a class="btn btn-main" href="#/admin/contract">{t.noModelAdminAction}</a>
      {:else}
        <p>{t.noModelCompany}</p>
      {/if}
    </div>
  {:else if draft.empty || !composer}
    <!-- The real preview takes over as soon as something is typed. -->
    <figure aria-label={t.sampleLabel}>
      <p class="sample" use:plain={segments}></p>
      <figcaption>
        <ViewSwitch veiled={view.veiled} onchange={(veiled) => view.set(veiled)} />
        <button
          class="btn btn-quiet"
          type="button"
          onclick={() => {
            draft.text = t.sample;
            draft.changed();
          }}>{t.use}</button
        >
      </figcaption>
    </figure>
  {/if}
</div>

<style>
  .project {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-bottom: 12px;
    color: var(--ink-2);
  }
  .home {
    width: 100%;
    max-width: 872px;
    margin: auto;
    padding: 40px 48px 32px 88px;
  }
  h1 {
    font-size: var(--text-display);
    font-stretch: 118%;
    font-weight: 660;
    letter-spacing: -0.025em;
    line-height: 1.1;
  }
  .subtitle {
    max-width: 64ch;
    margin-top: 12px;
    color: var(--ink-2);
    font-size: var(--text-body);
    text-wrap: pretty;
  }
  .together {
    margin: 0 auto;
    padding-top: clamp(56px, 19vh, 200px);
  }
  .field {
    margin-top: 28px;
  }
  .together figure {
    background: none;
  }
  figure {
    margin-top: 36px;
    padding: 22px 24px 18px;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
  }
  .sample {
    min-height: 5.4em;
    font-size: var(--text-l);
    line-height: 1.75;
    overflow-wrap: anywhere;
  }
  figcaption {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-top: 16px;
  }
  figcaption .btn {
    margin-right: -10px;
  }
  .missing {
    display: grid;
    gap: 8px;
    justify-items: start;
    margin-top: 32px;
    padding: 22px 24px;
    border: 1px solid var(--edge);
    border-radius: var(--r-panel);
    background: var(--raised);
  }
  .missing h2 {
    font-size: var(--text-l);
    font-weight: 620;
  }
  .missing p {
    color: var(--ink-2);
    text-wrap: pretty;
  }
  .missing .btn {
    margin-top: 8px;
  }
  @media (max-width: 760px) {
    .home {
      padding: 72px 16px 24px;
    }
    figure {
      margin-top: 24px;
      padding: 16px;
    }
    .sample {
      font-size: var(--text-body);
    }
  }
</style>
