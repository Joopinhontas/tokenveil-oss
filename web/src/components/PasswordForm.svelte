<script lang="ts">
  import { ApiError } from "../lib/api/client";
  import { describeError } from "../lib/i18n/errors";
  import { i18n } from "../lib/i18n/index.svelte";
  import { session } from "../lib/state/session.svelte";
  import Field from "./ui/Field.svelte";
  import Notice from "./ui/Notice.svelte";
  import Secret from "./ui/Secret.svelte";

  /** `main`: the only way to sign in on this page. */
  let { main = true }: { main?: boolean } = $props();

  const t = $derived(i18n.t.login);
  let username = $state("");
  let password = $state("");
  let busy = $state(false);
  let failure = $state("");

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    failure = "";
    try {
      await session.login(username.trim(), password);
    } catch (error) {
      failure = error instanceof ApiError && error.status === 401 ? t.wrong : describeError(error);
    } finally {
      busy = false;
    }
  }
</script>

<form class="stack" onsubmit={submit}>
  <Field label={t.username}>
    {#snippet children(field)}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" {...field} bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false" required autofocus={main} />
    {/snippet}
  </Field>
  <Field label={t.password}>
    {#snippet children(field)}
      <Secret {...field} bind:value={password} autocomplete="current-password" required />
    {/snippet}
  </Field>
  {#if failure}<Notice kind="error">{failure}</Notice>{/if}
  <button class="btn" class:btn-main={main} type="submit" disabled={busy}>{busy ? t.submitting : t.submit}</button>
</form>
