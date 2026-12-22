<script lang="ts">
  import { Download } from "lucide";
  import Async from "../../components/ui/Async.svelte";
  import CopyButton from "../../components/ui/CopyButton.svelte";
  import Icon from "../../components/ui/Icon.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Segmented from "../../components/ui/Segmented.svelte";
  import { workstations } from "../../lib/api/endpoints";
  import type { ManagedFile } from "../../lib/api/types";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { Resource } from "../../lib/state/resource.svelte";
  import { saveBlob } from "../../lib/util/browser";
  import { isWindows } from "../../lib/util/connect";

  const SYSTEMS: { value: ManagedFile["system"]; label: string }[] = [
    { value: "windows", label: "Windows" },
    { value: "macos", label: "macOS" },
    { value: "linux", label: "Linux" },
  ];
  const NAMES = { "claude-code": "Claude Code", codex: "Codex" };

  const t = $derived(i18n.t.workstations);
  const files = new Resource(workstations.files);
  let system = $state<ManagedFile["system"]>(isWindows ? "windows" : "macos");

  function save(file: ManagedFile) {
    saveBlob(new Blob([file.content], { type: "text/plain" }), file.path.split(/[/\\]/).pop()!);
  }
</script>

<Page title={t.title} intro={t.intro}>
  <Async of={files}>
    {#snippet children(ready)}
      {#if !ready.gateway}
        <Notice>{i18n.t.coding.insecure}</Notice>
      {:else}
        <div><Segmented label={i18n.t.coding.system} value={system} options={SYSTEMS} onchange={(value) => (system = value)} /></div>
        {#each ready.files.filter((file) => file.system === system) as file (file.client)}
          <section>
            <h2>{NAMES[file.client]}</h2>
            <p>{t.install} <code>{file.path}</code></p>
            {#if file.client === "codex" && system === "windows"}<p class="hint">{t.codexWindows}</p>{/if}
            <div class="actions">
              <button type="button" class="btn" onclick={() => save(file)}><Icon of={Download} size={16} />{t.download}</button>
              <CopyButton text={file.content} />
            </div>
            <details>
              <summary>{t.show}</summary>
              <!-- svelte-ignore a11y_no_noninteractive_tabindex (a long file must scroll with the keyboard) -->
              <pre tabindex="0">{file.content}</pre>
            </details>
          </section>
        {/each}
        <section>
          <h2>{t.after}</h2>
          <ul>
            <li>{t.key}</li>
            <li>{t.updates}</li>
            <li>{t.network}</li>
          </ul>
        </section>
      {/if}
    {/snippet}
  </Async>
</Page>

<style>
  section > :global(* + *) {
    margin-top: 10px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  code {
    overflow-wrap: anywhere;
  }
  pre {
    max-height: 320px;
    margin-top: 8px;
    padding: 12px;
    border-radius: var(--r-field);
    background: var(--sunk);
    overflow: auto;
  }
  ul {
    display: grid;
    gap: 8px;
    padding-left: 18px;
  }
</style>
