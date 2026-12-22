<script lang="ts">
  import Field from "../../components/ui/Field.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { adminConnectors } from "../../lib/api/endpoints";
  import type { AdminConnector, ConnectorAuth, ReadyConnector } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";

  /** Adds a connector, or changes one. The address and the kind of account stay: another one is another connector. */
  let { connector, ready = [], ondone }: { connector?: AdminConnector; ready?: ReadyConnector[]; ondone: (saved: AdminConnector) => void } =
    $props();

  const t = $derived(i18n.t.connectors);
  // The fields start from the connector, then belong to the person who types.
  const start = (() => connector)();
  let picked = $state("");
  let name = $state(start?.name ?? "");
  let url = $state(start?.url ?? "");
  let auth = $state<ConnectorAuth>(start?.auth ?? "oauth");
  let hosts = $state(start?.private_hosts.join("\n") ?? "");
  let key = $state("");
  let clientId = $state(start?.client_id ?? "");
  let clientSecret = $state("");
  let problem = $state("");
  let busy = $state(false);

  const entry = $derived(ready.find((one) => one.name === picked));

  function pick(wanted: string) {
    picked = wanted;
    const found = ready.find((one) => one.name === wanted);
    name = found?.name ?? "";
    url = found?.url ?? "";
    if (found) auth = "oauth";
  }

  async function save() {
    busy = true;
    problem = "";
    const private_hosts = hosts.split(/[\s,;]+/).filter(Boolean);
    const client = { client_id: clientId.trim(), client_secret: clientSecret.trim() };
    const given = auth === "key" && key.trim() ? { key: key.trim() } : {};
    try {
      if (connector) {
        const another = client.client_id !== (connector.client_id ?? "") || Boolean(client.client_secret);
        ondone(await adminConnectors.change(connector.id, { name, private_hosts, ...given, ...(auth === "oauth" && another && { client }) }));
      } else {
        ondone(
          await adminConnectors.add({ name, url, auth, private_hosts, ...given, ...(auth === "oauth" && client.client_id && { client }) }),
        );
      }
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<form
  class="stack"
  onsubmit={(event) => {
    event.preventDefault();
    void save();
  }}
>
  {#if !connector}
    <Field label={t.service} help={entry ? undefined : t.serviceHelp}>
      {#snippet children(field)}
        <select class="input" {...field} value={picked} onchange={(event) => pick(event.currentTarget.value)}>
          <option value="">{t.other}</option>
          {#each ready as one (one.name)}<option>{one.name}</option>{/each}
        </select>
      {/snippet}
    </Field>
    {#if entry}
      <p class="hint">
        <a href={entry.documentation} target="_blank" rel="noopener noreferrer">{t.documentation(entry.name)}</a>
      </p>
    {/if}
  {/if}
  <Field label={i18n.t.common.name}>
    {#snippet children(field)}<input class="input" {...field} required maxlength="60" bind:value={name} />{/snippet}
  </Field>
  {#if connector}
    <p class="hint address">{connector.url}</p>
  {:else}
    <Field label={t.address} help={url.includes("{host}") ? t.addressHost : t.addressHelp}>
      {#snippet children(field)}
        <input class="input" {...field} required placeholder={t.addressExample} bind:value={url} />
      {/snippet}
    </Field>
    <Field label={t.account} help={t.authHelp[auth]}>
      {#snippet children(field)}
        <select class="input" {...field} bind:value={auth}>
          {#each ["oauth", "key", "none"] as const as kind (kind)}<option value={kind}>{t.auth[kind]}</option>{/each}
        </select>
      {/snippet}
    </Field>
  {/if}
  {#if auth === "key"}
    <Field label={t.key} help={connector?.key_set ? t.keyKept : t.keyHelp} optional={Boolean(connector?.key_set)}>
      {#snippet children(field)}
        <input class="input" {...field} type="password" autocomplete="off" required={!connector?.key_set} bind:value={key} />
      {/snippet}
    </Field>
  {/if}
  <details open={Boolean(hosts || clientId)}>
    <summary>{t.advanced}</summary>
    <div class="stack inside">
      <Field label={t.hosts} help={t.hostsHelp} optional>
        {#snippet children(field)}<textarea class="input" {...field} rows="2" bind:value={hosts}></textarea>{/snippet}
      </Field>
      {#if auth === "oauth"}
        <Field label={t.clientId} help={t.clientHelp} optional>
          {#snippet children(field)}<input class="input" {...field} autocomplete="off" bind:value={clientId} />{/snippet}
        </Field>
        <Field label={t.clientSecret} optional>
          {#snippet children(field)}
            <input class="input" {...field} type="password" autocomplete="off" bind:value={clientSecret} />
          {/snippet}
        </Field>
      {/if}
    </div>
  </details>
  {#if problem}<Notice kind="error">{problem}</Notice>{/if}
  <div class="row end">
    <button class="btn btn-main" type="submit" disabled={busy}>{connector ? i18n.t.common.save : i18n.t.common.add}</button>
  </div>
</form>

<style>
  .address {
    overflow-wrap: anywhere;
  }
  a {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  summary {
    width: fit-content;
    min-height: 28px;
    cursor: pointer;
    font-weight: 560;
  }
  .inside {
    padding-top: 10px;
  }
  .end {
    justify-content: flex-end;
  }
</style>
