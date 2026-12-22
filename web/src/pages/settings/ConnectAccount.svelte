<script lang="ts">
  import CredentialFields from "../../components/ui/CredentialFields.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { account } from "../../lib/api/endpoints";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import type { PersonalProvider } from "../../lib/providers";
  import { session } from "../../lib/state/session.svelte";

  let { provider, ondone }: { provider: PersonalProvider; ondone: () => void } = $props();

  const t = $derived(i18n.t.accounts);
  let values = $state<Record<string, string>>({});
  let problem = $state("");
  let busy = $state(false);

  async function finish() {
    await session.refreshAccount();
    ondone();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = "";
    try {
      await account.link(provider.id, values);
      await finish();
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<form class="stack" onsubmit={submit}>
  <CredentialFields provider={provider.id} fields={provider.fields} bind:values />
  {#if problem}<Notice kind="error">{problem}</Notice>{/if}
  <button class="btn btn-main" type="submit" disabled={busy}>{busy ? i18n.t.common.testing : t.connect}</button>
</form>
