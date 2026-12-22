<script lang="ts">
  import { Download } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import { extension } from "../../lib/api/endpoints";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";

  const t = $derived(i18n.t.editor);
  const meta = new Resource(extension.meta);
</script>

<Page title={t.title} intro={t.intro}>
  <Async of={meta}>
    {#snippet children(info)}
      {#if info.available}
        <ol>
          <li>
            <p>{t.step1}</p>
            <a class="btn btn-main" href={extension.download} download={info.filename}>
              <Icon of={Download} size={16} />{t.download(info.version)}
            </a>
          </li>
          <li><p>{t.step2}</p></li>
          <li>
            <p>{t.step3}</p>
            <a class="btn" href="#/settings/keys/extension">{t.createKey}</a>
          </li>
        </ol>
      {:else}
        <Notice>{t.unavailable}</Notice>
      {/if}
    {/snippet}
  </Async>
</Page>

<style>
  ol {
    display: grid;
    gap: 24px;
    padding-left: 22px;
  }
  li::marker {
    font-weight: 660;
  }
  li p {
    margin-bottom: 10px;
    font-weight: 560;
  }
</style>
