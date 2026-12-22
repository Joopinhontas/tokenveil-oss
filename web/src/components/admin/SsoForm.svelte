<script lang="ts">
  import { untrack } from "svelte";
  import { admin, auth } from "../../lib/api/endpoints";
  import type { OidcConfig } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import CopyButton from "../ui/CopyButton.svelte";
  import Field from "../ui/Field.svelte";
  import Switch from "../ui/Switch.svelte";
  import TestedForm from "./TestedForm.svelte";

  let {
    config,
    onsaved,
    submitLabel,
  }: { config: OidcConfig; onsaved: () => void; submitLabel?: string | undefined } = $props();

  const t = $derived(i18n.t.directory);
  const FIELDS = [
    { name: "name", placeholder: "Entra ID", required: true },
    { name: "issuer", placeholder: "https://login.microsoftonline.com/…/v2.0", required: true },
    { name: "client_id", placeholder: "", required: true },
    { name: "client_secret", placeholder: "", required: true },
    { name: "admin_group", placeholder: "tokenveil-admins", required: false },
    { name: "user_group", placeholder: "tokenveil", required: false },
  ] as const;
  /** Only shown when the server knows the field. */
  const fields = $derived(FIELDS.filter((field) => field.name in config || field.name === "name"));

  let values = $state<OidcConfig>(untrack(() => ({ ...config, enabled: config.enabled || !config.issuer })));
  const isLocked = (name: string) => config.locked?.includes(name) ?? false;
  const callback = $derived(config.redirect_uri || location.origin + auth.oidcCallback);

  /** The names of the locked fields belong to the server: they are not sent back. */
  function payload(): OidcConfig {
    const { locked: _, redirect_uri: __, logout_uri: ___, ...rest } = $state.snapshot(values);
    return rest;
  }
</script>

<TestedForm
  test={() => admin.testOidc(payload())}
  save={async () => {
    await admin.setOidc(payload());
    onsaved();
  }}
  {submitLabel}
  locked={fields.every((field) => isLocked(field.name))}
>
  <Field label={t.redirect}>
    {#snippet children({ id })}
      <div class="line">
        <input class="input mono" {id} value={callback} readonly />
        <CopyButton text={callback} kind="icon" />
      </div>
    {/snippet}
  </Field>
  {#each fields as item (item.name)}
    <Field label={t.ssoFields[item.name]} optional={!item.required} locked={isLocked(item.name)}>
      {#snippet children(field)}
        <input
          class="input"
          {...field}
          type={item.name === "client_secret" ? "password" : item.name === "issuer" ? "url" : "text"}
          bind:value={values[item.name]}
          placeholder={item.placeholder}
          required={item.required}
          autocomplete="off"
          spellcheck="false"
        />
      {/snippet}
    </Field>
  {/each}
  {#if values.create_accounts !== undefined}
    <Switch
      label={t.ssoCreate}
      checked={values.create_accounts}
      disabled={isLocked("create_accounts")}
      onchange={(on) => (values.create_accounts = on)}
    />
  {/if}
  {#if values.session_hours !== undefined}
    <details>
      <summary>{t.ssoAdvanced}</summary>
      <div class="stack">
        <Field label={t.sessionHours} help={t.sessionHoursHelp} locked={isLocked("session_hours")}>
          {#snippet children(field)}
            <input class="input" {...field} type="number" min="1" max="720" bind:value={values.session_hours} required />
          {/snippet}
        </Field>
        <Field label={t.keyDays} help={t.keyDaysHelp} locked={isLocked("key_days")}>
          {#snippet children(field)}
            <input class="input" {...field} type="number" min="1" max="365" bind:value={values.key_days} required />
          {/snippet}
        </Field>
        {#if config.logout_uri}
          <Field label={t.logoutUri} help={t.logoutUriHelp}>
            {#snippet children({ id, "aria-describedby": describedby })}
              <div class="line">
                <input class="input mono" {id} aria-describedby={describedby} value={config.logout_uri} readonly />
                <CopyButton text={config.logout_uri ?? ""} kind="icon" />
              </div>
            {/snippet}
          </Field>
        {/if}
      </div>
    </details>
  {/if}
  <Switch
    label={t.ssoEnabled}
    checked={values.enabled}
    disabled={isLocked("enabled")}
    onchange={(on) => (values.enabled = on)}
  />
</TestedForm>

<style>
  summary {
    width: fit-content;
    padding: 4px 0;
    color: var(--ink-2);
    font-weight: 560;
    cursor: pointer;
  }
  details .stack {
    margin-top: 10px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .mono {
    font-size: var(--text-s);
  }
</style>
