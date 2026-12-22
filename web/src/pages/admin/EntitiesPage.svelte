<script lang="ts">
  import { Check } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Confirm from "../../components/ui/Confirm.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Switch from "../../components/ui/Switch.svelte";
  import { admin } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import { familyOf, type Family } from "../../lib/tokens/families";

  const t = $derived(i18n.t.entities);
  const FAMILIES: Family[] = ["identity", "contact", "network", "finance", "secret", "custom"];
  const settings = new Resource(admin.entities);
  let turningOff = $state<string | null>(null);

  async function set(type: string, masked: boolean) {
    const { disabled } = settings.value!;
    await admin.setEntities(masked ? disabled.filter((item) => item !== type) : [...disabled, type]);
    await settings.load();
  }
</script>

<Page title={t.title} intro={t.intro}>
  <Async of={settings}>
    {#snippet children({ available, disabled })}
      {#if disabled.length}
        <Notice kind="error" title={t.offWarning(disabled.length)}>
          {disabled.map((type) => i18n.type(type)).join(", ")}
        </Notice>
      {:else}
        <p class="all"><Icon of={Check} size={16} />{t.allOn}</p>
      {/if}
      {#each FAMILIES as family (family)}
        {@const types = available.filter((type) => familyOf(type) === family)}
        {#if types.length}
          <section aria-labelledby="family-{family}">
            <h2 id="family-{family}">{i18n.t.families[family]}</h2>
            <ul class="lines" role="list">
              {#each types as type (type)}
                <li>
                  <Switch
                    label={i18n.type(type)}
                    checked={!disabled.includes(type)}
                    onchange={(masked) => {
                      if (masked) set(type, true).catch((error) => toasts.fail(error));
                      else turningOff = type;
                    }}
                  />
                </li>
              {/each}
            </ul>
          </section>
        {/if}
      {/each}
    {/snippet}
  </Async>
</Page>

{#if turningOff}
  {@const type = turningOff}
  <Confirm
    title={t.confirm(i18n.type(type))}
    help={t.confirmHelp}
    action={t.confirmAction}
    onconfirm={() => set(type, false)}
    onclose={() => (turningOff = null)}
  />
{/if}

<style>
  .all {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 560;
  }
  h2 {
    margin-bottom: 8px;
    font-weight: 620;
  }
  .lines > li {
    min-height: 48px;
    padding: 6px 0;
  }
</style>
