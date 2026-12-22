<script lang="ts">
  import { Globe, Plug, SquareTerminal, Wrench } from "lucide";
  import { i18n } from "../../lib/i18n/index.svelte";
  import { memory } from "../../lib/state/memory.svelte";
  import { tools } from "../../lib/state/tools.svelte";
  import { toasts } from "../../lib/state/toasts.svelte";
  import type { ToolChoice } from "../../lib/api/types";
  import Icon from "../ui/Icon.svelte";
  import { place } from "../ui/place";
  import Switch from "../ui/Switch.svelte";

  /** What the AI may use in this conversation. One line per tool that the company opened. */
  let {
    conversation,
    project,
    joint,
    onmemory,
  }: {
    conversation: number;
    project: number | null;
    /** Several people write here: the memory of nobody is used. */
    joint: boolean;
    /** The memory was turned on or off here. */
    onmemory: () => void;
  } = $props();

  const t = $derived(i18n.t.tools);
  const choice = $derived(tools.of(conversation));
  const plugged = $derived(tools.usable.filter((one) => choice.connectors.includes(one.id)));
  const on = $derived([...(choice.web ? [t.webShort] : []), ...(choice.code ? [t.codeShort] : []), ...plugged.map((one) => one.name)]);

  const without = $derived(memory.without(conversation));

  let open = $state(false);
  let button: HTMLButtonElement;
  let panel = $state<HTMLElement>();

  function change(changes: Partial<ToolChoice>) {
    tools.change(conversation, changes).catch((error) => toasts.fail(error));
  }

  function remember(use: boolean) {
    memory.use(conversation, use).then(onmemory, (error) => toasts.fail(error));
  }

  function close(refocus = true) {
    open = false;
    if (refocus) button.focus();
  }

  $effect(() => {
    if (!open || !panel) return;
    panel.showPopover();
    const release = place(panel, button);
    panel.querySelector<HTMLElement>("[role=switch]")?.focus({ preventScroll: true });
    return release;
  });
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && event.target instanceof Node && !panel?.contains(event.target) && !button.contains(event.target)) {
      close(false);
    }
  }}
/>

<button
  bind:this={button}
  class="trigger"
  class:on={on.length}
  type="button"
  aria-haspopup="dialog"
  aria-expanded={open}
  aria-label={t.button(on)}
  title={t.button(on)}
  onclick={() => (open ? close() : (open = true))}
>
  {#if choice.web}<Icon of={Globe} size={16} />{/if}
  {#if choice.code}<Icon of={SquareTerminal} size={16} />{/if}
  {#if plugged.length}<Icon of={Plug} size={16} />{/if}
  {#if !on.length}<Icon of={Wrench} size={16} />{/if}
  <span>{on.length ? on.join(", ") : t.title}</span>
</button>

{#if open}
  <div
    bind:this={panel}
    class="panel stack"
    popover="manual"
    role="dialog"
    aria-label={t.title}
    tabindex="-1"
    onkeydown={(event) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      close();
    }}
    onfocusout={(event) => {
      if (event.relatedTarget instanceof Node && !panel?.contains(event.relatedTarget)) close(false);
    }}
  >
    {#if tools.offered?.web}
      <Switch label={t.web} help={t.webHelp} checked={choice.web} onchange={(web) => change({ web })} />
    {/if}
    {#if tools.offered?.code}
      <Switch label={t.code} help={t.codeHelp} checked={choice.code} onchange={(code) => change({ code })} />
      {#if choice.code}
        <Switch
          label={t.trusted}
          help={t.trustedHelp}
          checked={choice.trusted}
          onchange={(trusted) => change({ trusted })}
        />
      {/if}
    {/if}
    {#if memory.on && !joint}
      <Switch
        label={i18n.t.memory.inChat}
        help={without ? i18n.t.memory.inChatOff : i18n.t.memory.inChatHelp(memory.lines(project).length)}
        checked={!without}
        onchange={remember}
      />
    {/if}
    {#if tools.offered?.connectors}
      <p class="part">{t.connectors}</p>
      {#each tools.usable as one (one.id)}
        <Switch
          label={one.name}
          help={one.real_values ? t.connectorReal(one.host) : t.connectorTokens(one.host)}
          checked={choice.connectors.includes(one.id)}
          onchange={(on) =>
            change({ connectors: on ? [...choice.connectors, one.id] : choice.connectors.filter((id) => id !== one.id) })}
        />
      {/each}
      <a class="link" href="#/settings/connectors">{tools.usable.length ? t.connectorsManage : t.connectorsNone}</a>
    {/if}
  </div>
{/if}

<style>
  .trigger {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    min-width: var(--control);
    min-height: var(--control);
    padding: 0 10px;
    border-radius: var(--r-field);
    color: var(--ink-2);
    font-weight: 540;
    white-space: nowrap;
  }
  .trigger:hover,
  .on {
    color: var(--ink);
  }
  .trigger:hover {
    background: var(--hover);
  }
  .on {
    font-weight: 620;
  }
  .panel {
    position: fixed;
    inset: auto;
    height: fit-content;
    width: min(340px, calc(100vw - 16px));
    max-height: min(440px, calc(100dvh - 120px));
    margin: 0;
    padding: 16px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--r-panel);
    background: var(--raised);
    box-shadow: var(--float);
    color: var(--ink);
  }
  .part {
    color: var(--ink-2);
    font-size: var(--text-s);
    font-weight: 620;
  }
  .link {
    width: fit-content;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .trigger span {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  @media (max-width: 640px) {
    .trigger {
      justify-content: center;
      padding: 0 8px;
    }
    .trigger span {
      display: none;
    }
  }
</style>
