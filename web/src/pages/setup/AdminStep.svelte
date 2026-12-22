<script lang="ts">
  import Field from "../../components/ui/Field.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Secret from "../../components/ui/Secret.svelte";
  import { setup } from "../../lib/api/endpoints";
  import { describeError } from "../../lib/i18n/errors";
  import { i18n } from "../../lib/i18n/index.svelte";

  let { ondone }: { ondone: () => void } = $props();

  const t = $derived(i18n.t.setup);
  const MIN = 12;
  let code = $state("");
  let username = $state("admin");
  let password = $state("");
  let touched = $state(false);
  let problem = $state("");
  let busy = $state(false);
  const missing = $derived(Math.max(0, MIN - password.length));

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    touched = true;
    if (missing) return;
    busy = true;
    problem = "";
    try {
      await setup.admin(code.trim(), username.trim(), password);
      ondone();
    } catch (error) {
      problem = describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<form class="stack" onsubmit={submit}>
  <Field label={t.code}>
    {#snippet children(field)}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input mono" {...field} bind:value={code} autocomplete="one-time-code" spellcheck="false" required autofocus />
      <p class="hint">{t.codeHelp} <code>docker logs tokenveil</code></p>
    {/snippet}
  </Field>
  <Field label={t.username}>
    {#snippet children(field)}
      <input class="input" {...field} bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false" required />
    {/snippet}
  </Field>
  <Field label={t.password} help={t.passwordHelp} {...touched && missing ? { error: t.passwordShort(missing) } : {}}>
    {#snippet children(field)}
      <Secret {...field} bind:value={password} autocomplete="new-password" onblur={() => (touched = password.length > 0)} required />
    {/snippet}
  </Field>
  {#if problem}<Notice kind="error">{problem}</Notice>{/if}
  <button class="btn btn-main" type="submit" disabled={busy}>{t.adminSubmit}</button>
</form>

<style>
  code {
    color: var(--ink);
  }
</style>
