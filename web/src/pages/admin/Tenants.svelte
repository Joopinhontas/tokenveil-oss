<script lang="ts">
  import { Pencil, Trash2 } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Menu from "../../components/ui/Menu.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Section from "../../components/ui/Section.svelte";
  import { admin } from "../../lib/api/endpoints";
  import type { Tenant } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";

  type Draft = { id: number | null; name: string; group_dn: string };

  const t = $derived(i18n.t.directory);
  const list = new Resource(admin.tenants);
  let draft = $state<Draft | null>(null);
  let removing = $state.raw<Tenant | null>(null);
  let problem = $state("");
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!draft || busy) return;
    const { id, ...body } = $state.snapshot(draft);
    problem = "";
    busy = true;
    try {
      await (id === null ? admin.addTenant(body) : admin.updateTenant(id, body));
      draft = null;
      await list.load();
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<Section title={t.tenants} intro={t.tenantsIntro}>
  {#snippet action()}
    <button class="btn" type="button" onclick={() => (draft = { id: null, name: "", group_dn: "" })}>
      {t.tenantAdd}
    </button>
  {/snippet}
  <Async of={list}>
    {#snippet children(tenants)}
      {#if tenants.length}
        <ul class="lines" role="list">
          {#each tenants as tenant (tenant.id)}
            <li>
              <div class="grow">
                <p class="name">{tenant.name}</p>
                <p class="hint dn">{tenant.group_dn}</p>
              </div>
              <span class="hint num">{t.tenantCount(tenant.current_count)}</span>
              <Menu
                label="{i18n.t.common.more}, {tenant.name}"
                items={[
                  { label: i18n.t.common.edit, icon: Pencil, onselect: () => (draft = { id: tenant.id, name: tenant.name, group_dn: tenant.group_dn }) },
                  { label: i18n.t.common.delete, icon: Trash2, danger: true, onselect: () => (removing = tenant) },
                ]}
              />
            </li>
          {/each}
        </ul>
      {/if}
    {/snippet}
  </Async>
</Section>

{#if draft}
  <Dialog title={draft.id === null ? t.tenantAdd : draft.name} onclose={() => (draft = null)}>
    <form class="stack" onsubmit={submit}>
      <Field label={t.tenantName}>
        {#snippet children(field)}<input class="input" {...field} bind:value={draft!.name} required />{/snippet}
      </Field>
      <Field label={t.tenantGroup}>
        {#snippet children(field)}
          <input class="input" {...field} bind:value={draft!.group_dn} spellcheck="false" placeholder="CN=Support,OU=Groupes,DC=entreprise,DC=local" required />
        {/snippet}
      </Field>
      {#if problem}<Notice kind="error">{problem}</Notice>{/if}
      <button class="btn btn-main" type="submit" disabled={busy}>{i18n.t.common.save}</button>
    </form>
  </Dialog>
{:else if removing}
  {@const tenant = removing}
  <Confirm
    title={t.tenantRemove}
    help={t.tenantRemoveHelp}
    onconfirm={async () => {
      await admin.removeTenant(tenant.id);
      await list.load();
    }}
    onclose={() => (removing = null)}
  />
{/if}

<style>
  .name {
    font-weight: 580;
  }
  .dn {
    overflow-wrap: anywhere;
  }
</style>
