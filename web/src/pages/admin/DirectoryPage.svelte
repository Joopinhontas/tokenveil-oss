<script lang="ts">
  import Async from "../../components/ui/Async.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Section from "../../components/ui/Section.svelte";
  import LdapForm from "../../components/admin/LdapForm.svelte";
  import SignInMethod from "../../components/admin/SignInMethod.svelte";
  import SsoForm from "../../components/admin/SsoForm.svelte";
  import { admin } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Tenants from "./Tenants.svelte";

  const t = $derived(i18n.t.directory);
  const method = new Resource(admin.backend);
  const ldap = new Resource(admin.ldap);
  const oidc = new Resource(admin.oidc);
  /** The directory was chosen before it has an address: the server would refuse, so its form comes first. */
  let first = $state(false);

  async function use(backend: "local" | "ldap") {
    first = backend === "ldap" && !ldap.value?.LDAP_SERVER;
    if (!first && backend !== method.value?.backend) await change(backend);
  }

  async function change(backend: "local" | "ldap") {
    await admin.setBackend(backend);
    toasts.show(t.changed);
    await method.load();
  }

  async function saved() {
    if (first) await change("ldap");
    first = false;
    await ldap.load();
  }
</script>

<Page title={t.title} intro={t.intro}>
  <Section title={t.method}>
    <Async of={method}>
      {#snippet children(current)}
        <SignInMethod
          value={first ? "ldap" : current.backend}
          locked={current.locked?.includes("backend")}
          onchange={use}
        />
      {/snippet}
    </Async>
  </Section>
  {#if first || method.value?.backend === "ldap" || ldap.value?.LDAP_SERVER}
    <Section title={t.ldapTitle}>
      {#if first}<Notice>{t.ldapFirst}</Notice>{/if}
      <Async of={ldap}>
        {#snippet children(config)}<LdapForm {config} onsaved={saved} submitLabel={first ? t.ldapStart : undefined} />{/snippet}
      </Async>
    </Section>
  {/if}
  {#if oidc.value}
    <Section title={t.ssoTitle} intro={t.ssoHelp}><SsoForm config={oidc.value} onsaved={() => void oidc.load()} /></Section>
  {/if}
  {#if method.value?.backend === "ldap"}<Tenants />{/if}
</Page>
