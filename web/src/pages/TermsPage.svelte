<script lang="ts">
  import Page from "../components/ui/Page.svelte";
  import { terms } from "../lib/api/endpoints";
  import { i18n } from "../lib/i18n/index.svelte";
  import { Resource } from "../lib/state/resource.svelte";
  import { session } from "../lib/state/session.svelte";
  import TermLists from "./terms/TermLists.svelte";
  import TermForm from "./terms/TermForm.svelte";
  import TermImport from "./terms/TermImport.svelte";
  import TermList from "./terms/TermList.svelte";

  const t = $derived(i18n.t.terms);
  const list = new Resource(terms.list);
</script>

<Page title={t.title} intro={t.intro}>
  <TermForm onadded={() => void list.load()} />
  <TermList {list} />
  {#if session.isAdmin}
    <TermLists />
    <TermImport onimported={() => void list.load()} />
  {:else}
    <p class="hint">{t.organisation}</p>
  {/if}
</Page>
