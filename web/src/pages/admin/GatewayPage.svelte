<script lang="ts">
  import ActivityTable from "../../components/ActivityTable.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { gateway } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";

  const list = new Resource(async () => (await gateway.allActivity()) ?? []);
</script>

<Page title={i18n.t.admin.activity} intro={i18n.t.activity.introAll} wide><ActivityTable {list} people /></Page>
