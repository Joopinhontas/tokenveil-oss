<script lang="ts">
  import LdapForm from "../../components/admin/LdapForm.svelte";
  import SsoForm from "../../components/admin/SsoForm.svelte";
  import Async from "../../components/ui/Async.svelte";
  import Choices from "../../components/ui/Choices.svelte";
  import { admin } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  let { ondone }: { ondone: () => void } = $props();

  type Way = "local" | "ldap" | "sso";
  const t = $derived(i18n.t.directory);
  const ldap = new Resource(admin.ldap);
  const oidc = new Resource(admin.oidc);
  let way = $state<Way>("local");

  async function useLdap() {
    try {
      await admin.setBackend("ldap");
      ondone();
    } catch (error) {
      toasts.fail(error);
    }
  }
</script>

<Choices
  label={t.method}
  value={way}
  options={[
    { value: "local" as Way, label: t.local, help: i18n.t.setup.signinLocalHelp },
    { value: "ldap" as Way, label: t.ldap, help: t.ldapHelp },
    ...(oidc.value ? [{ value: "sso" as Way, label: t.sso, help: t.ssoHelp }] : []),
  ]}
  onchange={(value) => (way = value)}
/>
{#if way === "ldap"}
  <Async of={ldap}>
    {#snippet children(config)}<LdapForm {config} onsaved={useLdap} submitLabel={i18n.t.setup.next} />{/snippet}
  </Async>
{:else if way === "sso" && oidc.value}
  <SsoForm config={oidc.value} onsaved={ondone} submitLabel={i18n.t.setup.next} />
{:else}
  <button class="btn btn-main" type="button" onclick={ondone}>{i18n.t.setup.next}</button>
{/if}
{#if way !== "local"}
  <button class="btn btn-quiet" type="button" onclick={ondone}>{i18n.t.setup.later}</button>
{/if}
