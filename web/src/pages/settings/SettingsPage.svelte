<script lang="ts">
  import type { Component } from "svelte";
  import SubNav from "../../components/shell/SubNav.svelte";
  import { extension } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { router } from "../../lib/state/router.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { tools } from "../../lib/state/tools.svelte";
  import AccountsPage from "./AccountsPage.svelte";
  import ActivityPage from "./ActivityPage.svelte";
  import CodingPage from "./CodingPage.svelte";
  import ConnectorsPage from "./ConnectorsPage.svelte";
  import EditorPage from "./EditorPage.svelte";
  import GeneralPage from "./GeneralPage.svelte";
  import HistoryPage from "./HistoryPage.svelte";
  import KeysPage from "./KeysPage.svelte";
  import MemoryPage from "./MemoryPage.svelte";

  const t = $derived(i18n.t.settings);
  const editor = new Resource(extension.meta);

  const pages = $derived<{ id: string; label: string; page: Component }[]>([
    { id: "general", label: t.general, page: GeneralPage },
    ...(session.canConnectAccounts || session.account?.personal_disabled?.length
      ? [{ id: "models", label: t.models, page: AccountsPage }]
      : []),
    // Someone who comes back from a sign-in learns how it ended, even when the connector closed meanwhile.
    ...(tools.offered?.connectors || router.path[1] === "connectors"
      ? [{ id: "connectors", label: i18n.t.connectors.title, page: ConnectorsPage }]
      : []),
    ...(memory.offered || router.path[1] === "memory" ? [{ id: "memory", label: i18n.t.memory.title, page: MemoryPage }] : []),
    { id: "coding", label: t.coding, page: CodingPage },
    { id: "activity", label: t.activity, page: ActivityPage },
    { id: "keys", label: t.keys, page: KeysPage },
    ...(editor.value?.available ? [{ id: "editor", label: t.editor, page: EditorPage }] : []),
    { id: "history", label: t.history, page: HistoryPage },
  ]);
  const current = $derived(pages.find((page) => page.id === router.path[1]) ?? pages[0]!);
</script>

<SubNav title={t.title} items={pages.map((page) => ({ ...page, href: `#/settings/${page.id}` }))} current={current.id}>
  <current.page />
</SubNav>
