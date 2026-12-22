<script lang="ts">
  import CopyButton from "../../components/ui/CopyButton.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Field from "../../components/ui/Field.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import { admin } from "../../lib/api/endpoints";
  import type { Role } from "../../lib/api/types";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { copyText, generatePassword } from "../../lib/util/browser";

  let { onclose, oncreated }: { onclose: () => void; oncreated: (name: string) => void } = $props();

  const t = $derived(i18n.t.users);
  let username = $state("");
  let password = $state(generatePassword());
  let role = $state<Role>("user");
  let problem = $state("");
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = "";
    try {
      // Nobody can read it again later. Copied now: a browser wants a click just before.
      if (!(await copyText(password))) toasts.show(i18n.t.errors.unknown, "error");
      await admin.createUser({ username: username.trim(), password, role });
      oncreated(username.trim());
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title={t.add} {onclose}>
  <form class="stack" onsubmit={submit}>
    <Field label={t.username}>
      {#snippet children(field)}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="input" {...field} bind:value={username} autocomplete="off" autocapitalize="none" spellcheck="false" required autofocus />
      {/snippet}
    </Field>
    <Field label={t.password} help={t.passwordHelp}>
      {#snippet children(field)}
        <div class="line">
          <input class="input mono" {...field} bind:value={password} autocomplete="off" spellcheck="false" required />
          <CopyButton text={() => password} kind="icon" />
        </div>
      {/snippet}
    </Field>
    <Field label={t.role}>
      {#snippet children({ readonly: _, ...field })}
        <select class="input" {...field} bind:value={role}>
          <option value="user">{t.roles.user}</option>
          <option value="admin">{t.roles.admin}</option>
        </select>
      {/snippet}
    </Field>
    {#if problem}<Notice kind="error">{problem}</Notice>{/if}
    <button class="btn btn-main" type="submit" disabled={busy || !username.trim() || !password}>{t.add}</button>
  </form>
</Dialog>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
  }
</style>
