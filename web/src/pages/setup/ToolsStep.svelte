<script lang="ts">
  import ToolsForm from "../../components/admin/ToolsForm.svelte";
  import { i18n } from "../../lib/i18n/index.svelte";

  let { ondone }: { ondone: () => void } = $props();
</script>

<p>{i18n.t.setup.toolsIntro}</p>
<ToolsForm />
<button class="btn btn-main" type="button" onclick={ondone}>{i18n.t.setup.next}</button>
