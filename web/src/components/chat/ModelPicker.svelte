<script lang="ts">
  import { Building2, Check, ChevronDown, CircleUser, TriangleAlert } from "lucide";
  import type { Source } from "../../lib/api/types";
  import { explainCode } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { session, sourceOf } from "../../lib/state/session.svelte";
  import Icon from "../ui/Icon.svelte";
  import { place } from "../ui/place";

  /** `company`: several people write here, and a personal account never answers them. */
  let { company = false }: { company?: boolean } = $props();

  const t = $derived(i18n.t.composer);
  const choice = $derived(company ? session.companyChoice : session.choice);
  const label = $derived(
    session.catalog
      .find((group) => group.provider === choice?.provider && (group.connection_id ?? null) === (choice?.connection ?? null))
      ?.models.find((model) => model.id === choice?.model)?.label ?? t.chooseModel,
  );
  const icons = { company: Building2, personal: CircleUser };
  const names = $derived({ company: t.company, personal: t.personal });

  /** Company models first, then the person's own account. One heading per account. */
  const groups = $derived(
    ((company ? ["company"] : ["company", "personal"]) as Source[]).flatMap((source) =>
      session.catalog
        .map((group) => ({
          source,
          provider: group.provider,
          connection: group.connection_id ?? null,
          name: group.connection || group.provider_label,
          problem: group.problem,
          reason: explainCode(group.problem_code),
          owner: group.source,
          models: group.models.filter((model) => sourceOf(group, model) === source),
        }))
        .filter((group) => group.models.length || (group.problem && group.owner === source)),
    ),
  );

  let open = $state(false);
  let button: HTMLButtonElement;
  let panel = $state<HTMLElement>();

  function close(refocus = true) {
    open = false;
    if (refocus) button.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    const options = [...(panel?.querySelectorAll<HTMLElement>("[role=option]") ?? [])];
    const index = options.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: options.length - 1 }[event.key];
    if (next !== undefined) {
      event.preventDefault();
      options[(next + options.length) % options.length]?.focus();
    } else if (event.key === "Escape") {
      event.stopPropagation();
      close();
    } else if (event.key === "Tab") {
      close(false);
    }
  }

  $effect(() => {
    if (!open || !panel) return;
    panel.showPopover();
    const release = place(panel, button);
    const first = panel.querySelector<HTMLElement>("[aria-selected=true]") ?? panel.querySelector<HTMLElement>("[role=option]");
    first?.focus({ preventScroll: true });
    if (first) panel.scrollTop = first.offsetTop - panel.clientHeight / 2;
    return release;
  });
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && event.target instanceof Node && !panel?.contains(event.target) && !button.contains(event.target)) {
      close(false);
    }
  }}
/>

<button
  bind:this={button}
  class="trigger"
  type="button"
  aria-haspopup="listbox"
  aria-expanded={open}
  aria-label="{t.model} : {label}{choice && session.catalogHasSources ? `, ${names[choice.source]}` : ''}"
  title={label}
  onclick={() => (open ? close() : (open = true))}
>
  {#if choice && session.catalogHasSources}
    <span class="source"><Icon of={icons[choice.source]} size={15} /><span>{names[choice.source]}</span></span>
  {/if}
  <span class="truncate">{label}</span>
  <Icon of={ChevronDown} size={15} />
</button>

{#if open}
  <div bind:this={panel} class="panel" popover="manual" role="presentation" {onkeydown}>
    <div role="listbox" aria-label={t.model} tabindex="-1">
    {#each groups as group, index (`${group.source} ${group.provider} ${group.connection}`)}
      {#if session.catalogHasSources && groups[index - 1]?.source !== group.source}
        <p class="contract" role="presentation" aria-hidden="true">
          <Icon of={icons[group.source]} size={15} />
          {group.source === "company" ? t.companyHelp : t.personalHelp}
        </p>
      {/if}
      <div role="group" aria-label={session.catalogHasSources ? `${names[group.source]}, ${group.name}` : group.name}>
        <p class="provider" aria-hidden="true">{group.name}</p>
        {#if group.problem}<p class="problem"><Icon of={TriangleAlert} size={14} />{i18n.t.errors.catalog} {group.reason ?? ""}</p>{/if}
        {#each group.models as model (model.id)}
          {@const on =
            choice?.provider === group.provider &&
            choice.model === model.id &&
            choice.source === group.source &&
            (choice.connection ?? null) === group.connection}
          <button
            type="button"
            role="option"
            aria-selected={on}
            onclick={() => {
              session.choose({ provider: group.provider, model: model.id, source: group.source, connection: group.connection }, company);
              close();
            }}
          >
            <span class="truncate" title={model.label}>{model.label}</span>
            {#if on}<Icon of={Check} size={16} />{/if}
          </button>
        {/each}
      </div>
    {/each}
    </div>
    <label class="check old">
      <input
        type="checkbox"
        checked={session.showOldModels}
        onchange={(event) => session.setShowOldModels(event.currentTarget.checked)}
      />
      {t.oldModels}
    </label>
  </div>
{/if}

<style>
  .problem {
    display: flex;
    gap: 6px;
    padding: 0 10px 6px;
    color: var(--bare);
    font-size: var(--text-s);
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    min-height: var(--control);
    padding: 0 8px 0 10px;
    border-radius: var(--r-field);
    color: var(--ink-2);
    font-weight: 540;
  }
  .trigger:hover {
    background: var(--hover);
    color: var(--ink);
  }
  .source {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding-right: 7px;
    border-right: 1px solid var(--line);
    white-space: nowrap;
  }
  .panel {
    position: fixed;
    inset: auto;
    height: fit-content;
    width: min(290px, calc(100vw - 16px));
    max-height: min(440px, calc(100dvh - 120px));
    margin: 0;
    padding: 6px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
    box-shadow: var(--float);
    color: var(--ink);
  }
  .contract {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 4px 2px;
    padding: 8px 6px;
    border-bottom: 1px solid var(--line);
    font-weight: 600;
  }
  [role="group"] + .contract {
    margin-top: 10px;
  }
  .provider {
    padding: 8px 10px 3px;
    color: var(--ink-3);
    font-size: var(--text-s);
  }
  [role="option"] {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    min-height: var(--control);
    padding: 6px 10px;
    border-radius: 6px;
    text-align: left;
  }
  [role="option"]:hover {
    background: var(--hover);
  }
  [role="option"][aria-selected="true"] {
    font-weight: 620;
  }
  [role="option"]:focus-visible {
    outline-offset: -2px;
  }
  .old {
    margin: 6px 4px 0;
    padding: 10px 6px 8px;
    border-top: 1px solid var(--line);
    color: var(--ink-2);
    font-size: var(--text-s);
  }
  /* The name of the model counts more than a word that the icon already says. */
  @container (max-width: 640px) {
    .source span {
      display: none;
    }
    .source {
      padding: 0;
      border: 0;
    }
  }
  /* On a phone, a name takes two lines rather than three letters. */
  @container (max-width: 480px) {
    .trigger {
      padding: 0 2px 0 6px;
      text-align: left;
    }
    .trigger .truncate {
      display: -webkit-box;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 2;
      line-clamp: 2;
      line-height: 1.2;
      white-space: normal;
    }
  }
</style>
