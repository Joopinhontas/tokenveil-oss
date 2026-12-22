<script lang="ts">
  import type { Component } from "svelte";
  import SubNav from "../../components/shell/SubNav.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { adminConnectors, contract, gateway, memory, toolsPolicy } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import AuditPage from "./AuditPage.svelte";
  import ConnectorsPage from "./ConnectorsPage.svelte";
  import ContractPage from "./ContractPage.svelte";
  import DirectoryPage from "./DirectoryPage.svelte";
  import EntitiesPage from "./EntitiesPage.svelte";
  import GatewayPage from "./GatewayPage.svelte";
  import MemoryPolicyPage from "./MemoryPolicyPage.svelte";
  import ProjectsPolicyPage from "./ProjectsPolicyPage.svelte";
  import ToolsPage from "./ToolsPage.svelte";
  import UsagePage from "./UsagePage.svelte";
  import UsersPage from "./UsersPage.svelte";
  import WorkstationsPage from "./WorkstationsPage.svelte";

  const t = $derived(i18n.t.admin);

  const contracts = session.isAdmin ? new Resource(contract.list) : null;
  const requests = session.isAdmin ? new Resource(gateway.allActivity) : null;
  const tools = session.isAdmin ? new Resource(toolsPolicy.get) : null;
  const connectors = session.isAdmin ? new Resource(adminConnectors.list) : null;
  const remembering = session.isAdmin ? new Resource(memory.policy) : null;
  const probing = $derived(contracts?.value === undefined && contracts?.error === null);

  /** What this server offers is not all known yet. */
  const waiting = $derived(
    [contracts, requests, tools, connectors, remembering].some((asked) => asked && asked.value === undefined && asked.error === null),
  );

  const pages = $derived<{ id: string; label: string; page: Component }[]>([
    ...(contracts?.value
      ? [
          { id: "contract", label: t.contract, page: ContractPage },
          { id: "usage", label: t.usage, page: UsagePage },
        ]
      : []),
    { id: "users", label: t.users, page: UsersPage },
    { id: "directory", label: t.directory, page: DirectoryPage },
    { id: "workstations", label: i18n.t.workstations.title, page: WorkstationsPage },
    { id: "entities", label: t.entities, page: EntitiesPage },
    ...(projects.offered ? [{ id: "projects", label: i18n.t.projects.title, page: ProjectsPolicyPage }] : []),
    ...(tools?.value ? [{ id: "tools", label: i18n.t.tools.title, page: ToolsPage }] : []),
    ...(remembering?.value ? [{ id: "memory", label: i18n.t.memory.title, page: MemoryPolicyPage }] : []),
    ...(connectors?.value ? [{ id: "connectors", label: i18n.t.connectors.title, page: ConnectorsPage }] : []),
    { id: "audit", label: t.audit, page: AuditPage },
    ...(requests?.value ? [{ id: "activity", label: t.activity, page: GatewayPage }] : []),
  ]);
  const asked = $derived(pages.find((page) => page.id === router.path[1]));
  const current = $derived(asked ?? (probing ? null : pages[0]!));
</script>

{#if session.isAdmin}
  <SubNav
    title={t.title}
    items={pages.map((page) => ({ ...page, href: `#/admin/${page.id}` }))}
    current={current?.id ?? ""}
    {waiting}
  >
    {#if current}<current.page />{/if}
  </SubNav>
{:else}
  <div class="refused"><Notice>{t.forbidden}</Notice></div>
{/if}

<style>
  .refused {
    max-width: 688px;
    margin: 64px auto;
    padding: 0 16px;
  }
</style>
