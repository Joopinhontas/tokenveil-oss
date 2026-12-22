<script lang="ts">
  import { untrack } from "svelte";
  import { admin } from "../../lib/api/endpoints";
  import type { LdapConfig, LdapField } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import Field from "../ui/Field.svelte";
  import Switch from "../ui/Switch.svelte";
  import TestedForm from "./TestedForm.svelte";

  let {
    config,
    onsaved,
    submitLabel,
  }: { config: LdapConfig; onsaved: () => void | Promise<void>; submitLabel?: string | undefined } = $props();

  const t = $derived(i18n.t.directory);
  type Delay = "LDAP_CHECK_MINUTES" | "LDAP_MAX_SILENCE_HOURS";
  type Shown = Exclude<LdapField, "LDAP_ALLOW_PLAIN" | Delay>;
  const MAIN: { name: Shown; placeholder: string; required?: boolean }[] = [
    { name: "LDAP_SERVER", placeholder: "ldaps://dc01.entreprise.local:636", required: true },
    { name: "LDAP_BASE_DN", placeholder: "OU=Utilisateurs,DC=entreprise,DC=local", required: true },
    { name: "LDAP_BIND_DN", placeholder: "CN=tokenveil,OU=Services,DC=entreprise,DC=local" },
    { name: "LDAP_BIND_PASSWORD", placeholder: "" },
  ];
  const MORE: { name: Shown; placeholder: string }[] = [
    { name: "LDAP_SEARCH_FILTER", placeholder: "(sAMAccountName={username})" },
    { name: "LDAP_REQUIRE_GROUP_DN", placeholder: "CN=TokenVeil,OU=Groupes,DC=entreprise,DC=local" },
    { name: "LDAP_USER_DN_TEMPLATE", placeholder: "uid={username},ou=people,dc=entreprise,dc=local" },
  ];
  /** Only shown when the server knows the field. */
  const DELAYS = untrack(() =>
    [
      { name: "LDAP_CHECK_MINUTES", max: 1440, help: "checkHelp" },
      { name: "LDAP_MAX_SILENCE_HOURS", max: 168, help: "silenceHelp" },
    ].filter(({ name }) => name in config),
  ) as { name: Delay; max: number; help: "checkHelp" | "silenceHelp" }[];
  const names = [...MAIN, ...MORE].map((field) => field.name);

  let values = $state<Record<string, string>>(
    untrack(() => Object.fromEntries([...names, ...DELAYS.map(({ name }) => name), "LDAP_USE_SSL", ...("LDAP_ALLOW_PLAIN" in config ? ["LDAP_ALLOW_PLAIN"] : [])].map((name) => [name, config[name as LdapField] ?? ""]))),
  );
  // A new directory starts as the example does: encrypted.
  if (untrack(() => !config.LDAP_SERVER)) values.LDAP_USE_SSL = "true";
  /** The address decides alone, whatever the switch says. */
  const byAddress = $derived(/^\s*ldaps:/i.test(values.LDAP_SERVER ?? ""));
  const encrypted = $derived(byAddress || values.LDAP_USE_SSL === "true");
  const isLocked = (name: string) => config.locked?.includes(name) ?? false;
</script>

{#snippet input(name: Shown, placeholder: string, required = false)}
  <Field label={t.fields[name]} optional={!required} locked={isLocked(name)}>
    {#snippet children(field)}
      <input
        class="input"
        {...field}
        type={name === "LDAP_BIND_PASSWORD" ? "password" : "text"}
        bind:value={values[name]}
        {placeholder}
        {required}
        autocomplete="off"
        spellcheck="false"
      />
    {/snippet}
  </Field>
{/snippet}

<TestedForm
  test={() => admin.testLdap(values)}
  save={async () => {
    await admin.setLdap(values);
    await onsaved();
  }}
  {submitLabel}
  locked={names.every(isLocked)}
>
  {#each MAIN as item (item.name)}{@render input(item.name, item.placeholder, item.required)}{/each}
  <Switch
    label={t.fields.LDAP_USE_SSL}
    help={byAddress ? t.ldapsByAddress : undefined}
    checked={encrypted}
    disabled={byAddress || isLocked("LDAP_USE_SSL")}
    onchange={(on) => (values.LDAP_USE_SSL = String(on))}
  />
  {#if "LDAP_ALLOW_PLAIN" in values && !encrypted}
    <Switch
      label={t.ldapPlain}
      help={t.ldapPlainHelp}
      checked={values.LDAP_ALLOW_PLAIN === "true"}
      disabled={isLocked("LDAP_ALLOW_PLAIN")}
      onchange={(on) => (values.LDAP_ALLOW_PLAIN = String(on))}
    />
  {/if}
  <details>
    <summary>{t.ldapAdvanced}</summary>
    <div class="stack">
      {#each MORE as item (item.name)}{@render input(item.name, item.placeholder)}{/each}
      {#each DELAYS as { name, max, help } (name)}
        <Field label={t.fields[name]} help={t[help]} locked={isLocked(name)}>
          {#snippet children(field)}
            <input
              class="input"
              {...field}
              type="number"
              min="1"
              {max}
              bind:value={() => values[name], (value) => (values[name] = String(value ?? ""))}
              required
            />
          {/snippet}
        </Field>
      {/each}
    </div>
  </details>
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
</style>
