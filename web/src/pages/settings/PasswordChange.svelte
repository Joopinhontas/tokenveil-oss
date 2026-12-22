<script lang="ts">
  import Field from "../../components/ui/Field.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Secret from "../../components/ui/Secret.svelte";
  import Section from "../../components/ui/Section.svelte";
  import { account } from "../../lib/api/endpoints";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";

  const t = $derived(i18n.t.general);
  let current = $state("");
  let next = $state("");
  let problem = $state("");
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = "";
    try {
      await account.changePassword(current, next);
      toasts.show(t.passwordChanged);
      await session.showLogin();
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<Section title={t.password} intro={t.passwordCloses}>
  <form class="stack" onsubmit={submit}>
    <!-- For the password manager. -->
    <input type="text" value={session.account?.username} autocomplete="username" readonly hidden />
    <Field label={t.currentPassword}>
      {#snippet children(field)}
        <div class="short"><Secret {...field} bind:value={current} autocomplete="current-password" required /></div>
      {/snippet}
    </Field>
    <Field label={t.newPassword} help={t.newPasswordHelp}>
      {#snippet children(field)}
        <div class="short"><Secret {...field} bind:value={next} autocomplete="new-password" required /></div>
      {/snippet}
    </Field>
    {#if problem}<Notice kind="error">{problem}</Notice>{/if}
    <div><button class="btn" type="submit" disabled={busy || !current || !next}>{t.changePassword}</button></div>
  </form>
</Section>

<style>
  .short {
    max-width: 340px;
  }
</style>
