<script lang="ts">
  import { Ban, Check, Clock, Copy, Download, Trash2 } from "lucide";
  import Veiled from "../../components/chat/Veiled.svelte";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Menu, { type MenuItem } from "../../components/ui/Menu.svelte";
  import { shares } from "../../lib/api/endpoints";
  import type { Share } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { elsewhere } from "../../lib/state/elsewhere.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { copyText, saveBlob } from "../../lib/util/browser";
  import { formatDateTime } from "../../lib/util/time";

  const t = $derived(i18n.t.share);
  const list = new Resource(shares.list);
  const icons = { active: Check, expired: Clock, revoked: Ban };
  let received = $state("");
  let removing = $state.raw<Share | null>(null);

  const attempt = (action: () => Promise<unknown>) => () => void action().catch((error) => toasts.fail(error));

  /** The masked beginning says more than "unnamed", and gives nothing away. */
  const nameOf = (share: Share) => share.title || share.files.join(", ") || share.anonymized_preview.trim() || t.untitled;

  function resume(code: string, name: string) {
    elsewhere.resume(code, name);
    router.go("#/share");
  }

  function actions(share: Share): MenuItem[] {
    const items: MenuItem[] = [];
    if (share.status === "active") {
      items.push({
        label: t.copyCode,
        icon: Copy,
        onselect: attempt(async () => {
          if (await copyText(share.share_code)) toasts.show(i18n.t.common.copied);
        }),
      });
      if (share.export_allowed) {
        items.push({
          label: t.export,
          icon: Download,
          onselect: attempt(async () => saveBlob(await shares.export(share.share_code), "correspondance.json")),
        });
      }
      items.push({
        label: t.revoke,
        icon: Ban,
        onselect: attempt(async () => {
          await shares.revoke(share.share_code);
          await list.load();
        }),
      });
    }
    items.push({ label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = share) });
    return items;
  }
</script>

<details>
  <summary>{t.codeLabel}</summary>
  <form onsubmit={(event) => (event.preventDefault(), resume(received.trim(), t.codeUsed))}>
    <Field label={t.code} help={t.codeHelp}>
      {#snippet children(field)}
        <div class="line">
          <input
            class="input mono"
            {...field}
            bind:value={received}
            placeholder={t.codePlaceholder}
            autocomplete="off"
            spellcheck="false"
            required
          />
          <button class="btn" type="submit" disabled={!received.trim()}>{t.codeUse}</button>
        </div>
      {/snippet}
    </Field>
  </form>
</details>

<Async of={list}>
  {#snippet children(items)}
    {#if items.length}
      <ul class="lines" role="list">
        {#each items as share (share.share_code)}
          <li class:off={share.status !== "active"}>
            <div class="grow">
              <p class="name"><Veiled text={nameOf(share)} /></p>
              {#if share.title && share.files.length}<p class="hint files">{share.files.join(", ")}</p>{/if}
              <p class="hint">
                {t.uses(share.uses)}, {share.expires_at ? t.until(formatDateTime(share.expires_at)) : t.unlimited}
              </p>
            </div>
            {#if share.status === "active"}
              <button class="btn btn-small" type="button" onclick={() => resume(share.share_code, nameOf(share))}>{t.resume}</button>
            {:else}
              <span class="tag"><Icon of={icons[share.status]} size={13} />{t.status[share.status]}</span>
            {/if}
            <span class="more"><Menu label="{i18n.t.common.more}, {nameOf(share)}" items={actions(share)} /></span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">{t.empty}</p>
    {/if}
  {/snippet}
</Async>

{#if removing}
  {@const share = removing}
  <Confirm
    title={t.removeConfirm}
    help={t.removeHelp}
    onconfirm={async () => {
      await shares.remove(share.share_code);
      await list.load();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  summary {
    width: fit-content;
    padding: 6px 0;
    font-weight: 560;
    cursor: pointer;
  }
  details[open] summary {
    margin-bottom: 8px;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .line .input {
    flex: 1 1 220px;
    width: auto;
  }
  .name,
  .files {
    overflow-wrap: anywhere;
  }
  .name {
    font-weight: 560;
  }
  /* The name keeps the width, the button goes under it. */
  @media (max-width: 560px) {
    li {
      flex-wrap: wrap;
    }
    .grow {
      flex: 1 1 calc(100% - 64px);
    }
    li > :not(.grow, .more) {
      order: 1;
    }
  }
  .off .name {
    color: var(--ink-2);
    font-weight: 450;
  }
</style>
