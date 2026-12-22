<script lang="ts">
  import { Ban, KeyRound, Trash2 } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import CopyButton from "../../components/ui/CopyButton.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { keys } from "../../lib/api/endpoints";
  import type { ApiKey } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { formatDate } from "../../lib/util/time";

  const t = $derived(i18n.t.keys);
  const list = new Resource(keys.list);

  const example = $derived(
    `curl ${location.origin}/api/v1/anonymize \\\n  -H "X-TV-API-Key: ${t.exampleKey}" \\\n  --json '${JSON.stringify({ text: t.exampleText })}'`,
  );

  /** The page that asked for a key, where its next step waits. */
  const from = ({ new: "coding", extension: "editor" } as Record<string, "coding" | "editor">)[router.path[2] ?? ""];
  const forExtension = from === "editor";
  let creating = $state(Boolean(from));
  let label = $state(from ? i18n.t[from].title : "");
  let expires = $state("90");
  let kind = $state<ApiKey["kind"]>(forExtension ? "extension" : "api");
  let busy = $state(false);
  let created = $state("");
  let removing = $state.raw<ApiKey | null>(null);

  async function create(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    try {
      const key = await keys.create({
        label: label.trim(),
        expires_in_days: expires === "none" ? null : Number(expires),
        kind,
      });
      created = key.key;
      label = "";
      await list.load();
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }

  function close() {
    creating = false;
    created = "";
    if (from && router.path[2]) router.go(`#/settings/${from}`, { replace: true });
  }

  function describe(key: ApiKey): string {
    const parts = [t.kinds[key.kind] ?? key.kind, key.last_used_at ? t.lastUsed(formatDate(key.last_used_at)) : t.unused];
    if (key.expires_at) {
      const over = key.expires_at * 1000 < Date.now();
      parts.push((over ? t.expired : t.expiresOn)(formatDate(key.expires_at)));
    }
    if (key.calls_today) parts.push(t.callsToday(key.calls_today));
    return parts.join(", ");
  }
</script>

<Page title={t.title} intro={t.intro}>
  {#snippet action()}
    <button class="btn btn-main" type="button" onclick={() => (creating = true)}>{t.create}</button>
  {/snippet}
  <Async of={list}>
    {#snippet children(items)}
      {#if items.length}
        <ul class="lines" role="list">
          {#each items as key (key.id)}
            {@const over = Boolean(key.revoked) || (key.expires_at !== null && key.expires_at * 1000 < Date.now())}
            <li>
              <Icon of={over ? Ban : KeyRound} size={18} />
              <div class="grow">
                <p class="name">{key.label} <span class="mono hint">{key.prefix}…</span></p>
                <p class="hint">{describe(key)}</p>
              </div>
              <button class="icon-btn" type="button" aria-label="{i18n.t.common.delete} {key.label}" onclick={() => (removing = key)}>
                <Icon of={Trash2} size={16} />
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="hint">{t.empty}</p>
      {/if}
    {/snippet}
  </Async>
  <details>
    <summary>{t.example}</summary>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre tabindex="0">{example}</pre>
  </details>
</Page>

{#if creating}
  <Dialog title={created ? t.newKey : t.create} onclose={close} firm={Boolean(created)}>
    {#if created}
      <p class="hint">{t.newKeyHelp}</p>
      <p class="key mono">{created}</p>
      <div class="row">
        <CopyButton text={created} kind="main" />
        <button class="btn btn-quiet" type="button" onclick={close}>{t.done}</button>
      </div>
    {:else}
      <form class="stack" onsubmit={create}>
        <Field label={t.label}>
          {#snippet children(field)}
            <!-- svelte-ignore a11y_autofocus -->
            <input class="input" {...field} bind:value={label} placeholder={t.labelPlaceholder} maxlength="80" required autofocus />
          {/snippet}
        </Field>
        <Field label={t.kind}>
          {#snippet children({ readonly: _, ...field })}
            <select class="input" {...field} bind:value={kind}>
              <option value="api">{t.kinds.api}</option>
              <option value="extension">{t.kinds.extension}</option>
            </select>
          {/snippet}
        </Field>
        <Field label={t.expires}>
          {#snippet children({ readonly: _, ...field })}
            <select class="input" {...field} bind:value={expires}>
              {#each Object.entries(t.expiresOptions) as [value, text] (value)}<option {value}>{text}</option>{/each}
            </select>
          {/snippet}
        </Field>
        <button class="btn btn-main" type="submit" disabled={busy || !label.trim()}>{t.create}</button>
      </form>
    {/if}
  </Dialog>
{:else if removing}
  {@const key = removing}
  <Confirm
    title={t.removeConfirm}
    help={t.removeHelp}
    onconfirm={async () => {
      await keys.remove(key.id);
      await list.load();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  .name {
    font-weight: 580;
    overflow-wrap: anywhere;
  }
  .key {
    padding: 12px 14px;
    border: 1px solid var(--edge);
    border-radius: var(--r-field);
    background: var(--raised);
    overflow-wrap: anywhere;
  }
</style>
