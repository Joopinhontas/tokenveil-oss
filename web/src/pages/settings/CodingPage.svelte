<script lang="ts">
  import Command from "../../components/ui/Command.svelte";
  import Notice from "../../components/ui/Notice.svelte";
  import Page from "../../components/ui/Page.svelte";
  import Segmented from "../../components/ui/Segmented.svelte";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { connectCommand, isProtected, isWindows, type Agent } from "../../lib/util/connect";

  const CLIENTS: { value: Agent; label: string }[] = [
    { value: "claude-code", label: "Claude Code" },
    { value: "codex", label: "Codex" },
  ];

  const t = $derived(i18n.t.coding);
  let client = $state<Agent>("claude-code");
  let system = $state<"unix" | "windows">(isWindows ? "windows" : "unix");
  const connect = $derived(connectCommand("connect", client, system));
  const disconnect = $derived(connectCommand("disconnect", client, system));
</script>

<Page title={t.title} intro={t.intro}>
  {#if !isProtected(location)}
    <Notice>{t.insecure}</Notice>
  {:else}
    <div class="choices">
      <Segmented label={t.tool} value={client} options={CLIENTS} onchange={(value) => (client = value)} />
      <Segmented
        label={t.system}
        value={system}
        options={[
          { value: "unix", label: t.unix },
          { value: "windows", label: "Windows" },
        ]}
        onchange={(value) => (system = value)}
      />
    </div>
    <ol>
      <li>
        <p>{t.key}</p>
        <a class="btn" href="#/settings/keys/new">{i18n.t.keys.create}</a>
      </li>
      <li>
        <p>{system === "windows" ? t.commandWindows : t.command}</p>
        <Command text={connect.command} />
        <p class="hint">{t.changes} <a href={connect.script} target="_blank" rel="noreferrer">{t.read}</a></p>
      </li>
      <li>
        <p>{t.check(client === "codex" ? "Codex" : "Claude Code")}</p>
        <a class="btn" href="#/settings/activity">{t.activity}</a>
      </li>
    </ol>
    <details>
      <summary>{t.undo}</summary>
      <p>{t.undoHelp}</p>
      <Command text={disconnect.command} />
    </details>
  {/if}
</Page>

<style>
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  ol {
    display: grid;
    gap: 24px;
    padding-left: 22px;
  }
  li {
    padding-left: 6px;
  }
  li > :global(* + *),
  details > :global(* + *) {
    margin-top: 8px;
  }
</style>
