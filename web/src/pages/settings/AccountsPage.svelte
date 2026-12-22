<script lang="ts">
  import { Check } from "lucide";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Dialog from "../../components/ui/Dialog.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { account } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { PERSONAL, type PersonalProvider } from "../../lib/providers";
  import { session } from "../../lib/state/session.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import ConnectAccount from "./ConnectAccount.svelte";

  const t = $derived(i18n.t.accounts);
  const current = $derived(session.account!);
  const offered = $derived(
    PERSONAL.filter((provider) => session.personalAllowed === null || session.personalAllowed.includes(provider.id)),
  );
  const disabled = $derived(
    PERSONAL.filter((provider) => current.personal_disabled?.includes(provider.id)).map((provider) => provider.name),
  );
  const demo = $derived(session.catalog.some((group) => group.provider === "demo"));

  let connecting = $state.raw<PersonalProvider | null>(null);
  let leaving = $state.raw<PersonalProvider | null>(null);
</script>

<Page title={t.title} intro={offered.length ? t.intro : undefined}>
  {#if disabled.length}<Notice>{t.switchedOff(disabled.join(", "))}</Notice>{/if}

  {#if offered.length}
    <ul class="lines" role="list">
      {#if demo}
        <li>
          <div class="grow">
            <p class="name">{i18n.t.setup.demo.split(".")[0]}</p>
            <p class="hint">{t.demo}</p>
          </div>
          <span class="state"><Icon of={Check} size={15} />{t.connected}</span>
        </li>
      {/if}
      {#each offered as provider (provider.id)}
        {@const linked = provider.linked(current)}
        <li>
          <div class="grow">
            <p class="name">{provider.name}</p>
            {#if linked && provider.id === "claude" && current.claude_link_method}
              <p class="hint">{t.methods[current.claude_link_method]}</p>
            {/if}
          </div>
          {#if linked}
            <span class="state"><Icon of={Check} size={15} />{t.connected}</span>
            <button class="btn btn-quiet btn-small" type="button" onclick={() => (leaving = provider)}>{t.disconnect}</button>
          {:else}
            <button
              class="btn btn-small"
              type="button"
              aria-label="{t.connect} {provider.name}"
              onclick={() => (connecting = provider)}>{t.connect}</button
            >
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</Page>

{#if connecting}
  {@const provider = connecting}
  <Dialog title="{t.connect} {provider.name}" onclose={() => (connecting = null)}>
    <ConnectAccount
      {provider}
      ondone={() => {
        toasts.show(t.connectedToast(provider.name));
        connecting = null;
      }}
    />
  </Dialog>
{:else if leaving}
  {@const provider = leaving}
  <Confirm
    title={t.disconnectConfirm(provider.name)}
    help={t.disconnectHelp}
    action={t.disconnect}
    onconfirm={async () => {
      await account.unlink(provider.id);
      await session.refreshAccount();
      toasts.show(t.disconnectedToast(provider.name));
    }}
    onclose={() => (leaving = null)}
  />
{/if}

<style>
  .name {
    font-weight: 580;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-weight: 560;
  }
</style>
