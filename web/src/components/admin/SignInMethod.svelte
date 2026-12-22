<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import Choices from "../ui/Choices.svelte";

  let {
    value,
    locked = false,
    onchange,
  }: { value: "local" | "ldap"; locked?: boolean | undefined; onchange: (value: "local" | "ldap") => Promise<void> } = $props();

  const t = $derived(i18n.t.directory);
  let busy = $state(false);
</script>

<Choices
  label={t.method}
  {value}
  {locked}
  disabled={busy}
  options={[
    { value: "local", label: t.local, help: t.localHelp },
    { value: "ldap", label: t.ldap, help: t.ldapHelp },
  ]}
  onchange={async (next) => {
    busy = true;
    try {
      await onchange(next);
    } catch (error) {
      toasts.fail(error);
    } finally {
      busy = false;
    }
  }}
/>
