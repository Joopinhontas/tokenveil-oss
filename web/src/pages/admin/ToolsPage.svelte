<script lang="ts">
  import ToolsForm from "../../components/admin/ToolsForm.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
</script>

<Page title={i18n.t.tools.title} intro={i18n.t.tools.policyIntro}><ToolsForm /></Page>
