<script lang="ts">
  import { ArrowDown, X } from "lucide";
  import { untrack } from "svelte";
  import Activity from "../components/chat/Activity.svelte";
  import Composer from "../components/chat/Composer.svelte";
  import Home from "../components/chat/Home.svelte";
  import Inspector from "../components/chat/Inspector.svelte";
  import MessageRow from "../components/chat/MessageRow.svelte";
  import Remember from "../components/chat/Remember.svelte";
  import { Follower } from "../components/chat/scroll";
  import ThreadHeader from "../components/chat/ThreadHeader.svelte";
  import TokenCard from "../components/chat/TokenCard.svelte";
  import Dialog from "../components/ui/Dialog.svelte";
  import Icon from "../components/ui/Icon.svelte";
  import Notice from "../components/ui/Notice.svelte";
  import { i18n } from "../lib/i18n/index.svelte";
  import { chats } from "../lib/state/chats.svelte";
  import { composerFor } from "../lib/state/composer.svelte";
  import { media } from "../lib/state/media.svelte";
  import { memory } from "../lib/state/memory.svelte";
  import { projects } from "../lib/state/projects.svelte";
  import { session } from "../lib/state/session.svelte";
  import type { Message } from "../lib/state/thread.svelte";
  import { toasts } from "../lib/state/toasts.svelte";
  import { view } from "../lib/state/view.svelte";

  /** 0 is the start screen. */
  let { id, project = null }: { id: number; /** Where a new conversation goes. */ project?: number | null } = $props();

  const t = $derived(i18n.t);
  const thread = $derived(chats.current?.id === id ? chats.current : null);
  const draft = $derived(composerFor(id, id ? null : project));
  const listed = $derived(chats.find(id));
  const closed = $derived(projects.isClosed((listed ?? thread?.head)?.project_id));
  /** Open to several people, as far as anything here knows. A conversation that is not listed belongs to somebody else. */
  const open = $derived(thread?.head?.shared ?? (listed ? listed.shared === true : chats.state !== "loading"));
  let looking = $state(!document.hidden);
  const masked = $derived(thread?.messages.reduce((sum, message) => sum + message.count, 0) ?? 0);
  const labels = $derived(
    new Map(session.catalog.flatMap((group) => group.models.map((model) => [`${group.provider}/${model.id}`, model.label]))),
  );
  const providers = $derived(new Map(session.catalog.map((group) => [group.provider, group.provider_label])));

  const canWrite = $derived(thread?.state !== "missing" && thread?.state !== "lost" && Boolean(id || session.choice || !session.catalogLoaded));

  let scroller = $state<HTMLElement>();
  let content = $state<HTMLElement>();
  let dock = $state<HTMLElement>();
  let follower: Follower | null = null;
  let atEnd = $state(true);
  let inspected = $state.raw<Message | null>(null);
  let card = $state.raw<{ token: string; value: string | null; anchor: Element } | null>(null);
  let announcement = $state("");

  $effect(() => {
    const current = id;
    untrack(() => {
      inspected = null;
      card = null;
      atEnd = true;
      if (current) chats.open(current);
      else chats.close();
    });
  });

  // The line is given back while nobody looks: a browser only opens a few to the same server.
  $effect(() => {
    const followed = looking && open && thread?.state === "ready" ? thread : null;
    if (followed) return untrack(() => followed.follow());
  });
  $effect(() => {
    if (thread?.live && listed?.unread) listed.unread = false;
  });

  $effect(() => {
    if (!scroller || !content) return;
    const created = (follower = new Follower(scroller, [content, dock], (end) => (atEnd = end)));
    created.toEnd();
    return () => created.destroy();
  });

  /** Not while a reply is being written, nor while the person writes. */
  const proposed = $derived(memory.on && id && !thread?.busy && draft.empty ? (memory.of(id)?.proposed ?? []) : []);
  $effect(() => {
    void listed?.project_id;
    if (memory.on && looking && thread?.state === "ready" && !thread.busy) void untrack(() => memory.look(id));
  });

  let wasBusy = false;
  $effect(() => {
    // What a colleague asks must not move what is being read here.
    const busy = Boolean(thread?.busy && (!thread.live || session.isMe(thread.asker)));
    if (wasBusy && !busy) announcement = t.thread.done;
    if (busy) {
      announcement = t.thread.writing;
      untrack(() => {
        if (!follower) return;
        follower.atEnd = atEnd = true;
        follower.toEnd();
      });
    }
    wasBusy = busy;
  });

  // A program belongs to this page: it does not go on behind another conversation.
  $effect(() => {
    const current = thread;
    return () => current?.leave();
  });
  $effect(() => {
    if (thread?.asks) announcement = thread.asks === "program" ? t.tools.askTitle : t.tools.sendAsks;
  });

  let lastSeen: Message | undefined;
  $effect(() => {
    const last = thread?.messages.findLast((message) => message.role === "user");
    if (last === lastSeen) return;
    if (lastSeen && thread?.live && last && last.order > lastSeen.order && !session.isMe(last.author)) {
      announcement = t.together.newMessage(last.author);
    }
    lastSeen = last;
  });

  function setView(veiled: boolean) {
    card = null;
    view.set(veiled, follower ? () => follower!.anchor() : undefined);
  }

  function leaveProject() {
    chats.move(id, null).then(
      () => (draft.failure = null),
      (error) => toasts.fail(error),
    );
  }

  function nameOf(message: Message): string {
    return (
      labels.get(`${message.provider}/${message.model}`) ??
      message.model ??
      (message.provider ? (providers.get(message.provider) ?? message.provider) : t.thread.assistant)
    );
  }

  function onclick(event: MouseEvent) {
    const element = event.target instanceof Element ? event.target.closest<HTMLElement>(".tk") : null;
    // Selecting text over a value must not open the card.
    if (!element?.dataset.token || !getSelection()?.isCollapsed) return;
    const value = element.querySelector(".tk-real")?.textContent ?? null;
    // A value this page does not know: a card with an empty value would look like a fault.
    if (value === "") return;
    card = { token: element.dataset.token, value, anchor: element };
  }

  function resend(question: Message | undefined) {
    if (question) void draft.resend(question.real, question.inClear);
  }
</script>

{#snippet composer()}<Composer state={draft} reply={Boolean(thread?.messages.length)} />{/snippet}

<svelte:document onvisibilitychange={() => (looking = !document.hidden)} />
<svelte:window
  onpagehide={() => thread?.leave()}
  onkeydown={(event) => {
    if (event.altKey && event.code === "KeyV" && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      setView(!view.veiled);
    }
  }}
/>

<div class="chat" data-view={view.veiled ? "veiled" : "real"}>
  <div class="main">
    {#if id}<ThreadHeader {id} {masked} onview={setView} gone={thread?.state === "missing" || thread?.state === "lost"} reading={thread?.state !== "ready"} />{/if}

    <!-- Clicking a value is a shortcut: the inspector gives the same information to keyboards. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scroll" bind:this={scroller} {onclick}>
      {#if !id}
        <Home {draft} project={projects.find(project)} composer={canWrite && !media.narrow ? composer : undefined} />
      {:else if thread?.state === "missing"}
        <div class="state">
          <Notice>
            {t.thread.missing}
            {#snippet action()}<a class="btn btn-small" href="#/">{t.thread.missingAction}</a>{/snippet}
          </Notice>
        </div>
      {:else if thread?.state === "lost"}
        <div class="state">
          <Notice>
            {t.together.lost}
            {#snippet action()}<a class="btn btn-small" href="#/">{t.thread.missingAction}</a>{/snippet}
          </Notice>
        </div>
      {:else if thread?.state === "failed"}
        <div class="state">
          <Notice kind="error">
            {t.thread.failed}
            {#snippet action()}
              <button class="btn btn-small" type="button" onclick={() => void thread.load()}>{t.common.retry}</button>
            {/snippet}
          </Notice>
        </div>
      {:else if thread?.state === "loading"}
        <div class="state bones" aria-busy="true" aria-label={t.common.loading}>
          <span></span><span></span><span></span>
        </div>
      {:else if thread}
        <div class="messages" class:many={thread.messages.length > 40} bind:this={content}>
          {#each thread.messages as message, index (message.id)}
            <MessageRow
              {message}
              question={thread.messages[index - 1]}
              modelName={nameOf(message)}
              programs={thread.programs}
              author={thread.joint && message.author ? (session.isMe(message.author) ? t.common.you : message.author) : undefined}
              selected={inspected === message}
              oninspect={() => (inspected = inspected === message ? null : message)}
              onresend={index === thread.messages.length - 1 && !thread.busy ? () => resend(thread.messages[index - 1]) : undefined}
            />
          {/each}
          {#if thread.unanswered && !thread.busy && thread.unanswered === thread.messages.at(-1)}
            {@const question = thread.unanswered}
            <div class="unanswered">
              <Notice>
                {t.thread.unanswered}
                {#snippet action()}
                  {#if !question.author || session.isMe(question.author)}
                    <button class="btn btn-small" type="button" onclick={() => resend(question)}>{t.thread.resend}</button>
                  {/if}
                {/snippet}
              </Notice>
            </div>
          {/if}
        </div>
      {/if}

      {#if canWrite && (id || media.narrow)}
        <div class="dock" class:active={thread?.live || thread?.busy} bind:this={dock}>
          {#if id && !atEnd && thread?.state === "ready"}
            <button class="to-end" type="button" aria-label={t.thread.toEnd} title={t.thread.toEnd} onclick={() => follower?.toEnd(true)}>
              <Icon of={ArrowDown} size={17} />
            </button>
          {/if}
          {#if closed}
            <div class="closed">
              <Notice kind="error">
                {t.projects.closedHelp}
                {#snippet action()}
                  <button class="btn btn-small" type="button" onclick={leaveProject}>{t.projects.leave}</button>
                {/snippet}
              </Notice>
            </div>
          {:else}
            {#if thread?.live || thread?.busy}<Activity {thread} />{/if}
            {#if proposed.length}<Remember lines={proposed} />{/if}
            {@render composer()}
          {/if}
        </div>
      {/if}
    </div>

  </div>

  {#if inspected}
    {@const title = inspected.role === "user" ? t.inspector.sent : t.inspector.received}
    {#if media.wide}
      <aside aria-label={title}>
        <header>
          <h2>{title}</h2>
          <button class="icon-btn" type="button" aria-label={t.common.close} onclick={() => (inspected = null)}>
            <Icon of={X} />
          </button>
        </header>
        <Inspector message={inspected} />
      </aside>
    {:else}
      <Dialog {title} width={620} onclose={() => (inspected = null)}><Inspector message={inspected} /></Dialog>
    {/if}
  {/if}
</div>

{#if card}
  {#key card}<TokenCard {...card} onclose={() => (card = null)} />{/key}
{/if}
<p class="sr-only" aria-live="polite">{announcement}</p>

<style>
  .closed {
    width: 100%;
  }
  .chat {
    display: flex;
    height: 100%;
    background: var(--sheet);
  }
  .chat[data-view="veiled"] {
    background: var(--veiled);
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .scroll {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable both-edges;
    scrollbar-width: thin;
  }
  .messages,
  .dock,
  .state {
    width: 100%;
    max-width: 872px;
    margin: 0 auto;
    padding: 0 48px 0 24px;
  }
  .messages {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 22px;
    padding-top: 28px;
    padding-bottom: 40px;
  }
  .many > :global(article:not(:nth-last-child(-n + 12))) {
    content-visibility: auto;
    contain-intrinsic-size: auto 180px;
  }
  /* A reply that others wait for shows up right after the messages. */
  .unanswered {
    margin-left: 64px;
    animation: appear 200ms 600ms both;
  }
  .state {
    padding-top: 32px;
  }
  .dock::before {
    content: "";
    position: absolute;
    z-index: -1;
    inset: 24px 0 0;
    background: var(--sheet);
  }
  .active::before {
    inset: 0;
  }
  [data-view="veiled"] .dock::before {
    background: var(--veiled);
  }
  /* Inside the scrolling area, to share its width, and always at the bottom. */
  .dock {
    position: sticky;
    z-index: 1;
    bottom: 0;
    margin-top: auto;
    padding: 0 48px calc(8px + env(safe-area-inset-bottom)) 88px;
  }
  .to-end {
    position: absolute;
    z-index: 1;
    right: 2px;
    bottom: 34px;
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border: 1px solid var(--edge);
    border-radius: 50%;
    background: var(--raised);
    box-shadow: var(--float);
  }
  .to-end:hover {
    background: var(--sunk);
  }
  aside {
    flex: none;
    width: 388px;
    padding: 10px 18px 24px;
    overflow-y: auto;
    border-left: 1px solid var(--line);
    background: var(--sheet);
    animation: slide 180ms var(--ease);
  }
  aside header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 44px;
    margin-bottom: 4px;
  }
  h2 {
    font-size: var(--text-l);
    font-weight: 620;
  }
  .bones {
    display: grid;
    align-content: start;
    gap: 22px;
    animation: appear 200ms 180ms both;
  }
  .bones span {
    height: 74px;
    margin-left: 64px;
    border-radius: var(--r-panel);
    background: var(--hover);
  }
  .bones span:nth-child(2) {
    height: 140px;
  }
  @keyframes slide {
    from {
      transform: translateX(16px);
      opacity: 0;
    }
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @media (max-width: 760px) {
    .messages {
      padding: 18px 16px 28px;
    }
    .dock {
      padding: 0 8px calc(8px + env(safe-area-inset-bottom));
    }
    .to-end {
      top: -50px;
      right: 14px;
      bottom: auto;
      width: 44px;
      height: 44px;
    }
    .state {
      padding: 20px 16px;
    }
    .unanswered,
    .bones span {
      margin-left: 0;
    }
    .scroll {
      scrollbar-gutter: auto;
    }
  }
</style>
