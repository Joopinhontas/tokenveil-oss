<script lang="ts">
  import { i18n } from "../../lib/i18n/index.svelte";

  /** The signature control: turns the sheet over. */
  let { veiled, onchange }: { veiled: boolean; onchange: (veiled: boolean) => void } = $props();

  const name = $props.id();
  const t = $derived(i18n.t.view);
</script>

<div class="switch" role="radiogroup" aria-label={t.label} title="Alt+V">
  <label class="real">
    <input class="sr-only" type="radio" {name} checked={!veiled} onchange={() => onchange(false)} />
    <span>{t.real}</span>
  </label>
  <label class="veiled">
    <input class="sr-only" type="radio" {name} checked={veiled} onchange={() => onchange(true)} />
    <span>{t.veiled}</span>
  </label>
</div>

<style>
  .switch {
    --cut: 11px;
    display: inline-grid;
    flex: none;
    grid-template-columns: 1fr 1fr;
    height: var(--control);
    isolation: isolate;
  }
  label {
    position: relative;
    display: grid;
    place-items: center;
    padding: 0 15px 0 17px;
    color: var(--ink-2);
    font-weight: 580;
    cursor: pointer;
  }
  .veiled {
    padding: 0 17px 0 15px;
    margin-left: -1px;
    font-stretch: 84%;
    letter-spacing: 0.01em;
  }
  /* Each half is drawn twice: the border, then the inside. */
  label::before,
  label::after {
    content: "";
    position: absolute;
    z-index: -1;
    inset: 0;
    background: var(--edge);
  }
  label::after {
    inset: 1.25px;
    background: var(--sheet);
  }
  .real::before,
  .real::after {
    clip-path: polygon(var(--cut) 0, 100% 0, 100% 100%, var(--cut) 100%, 0 50%);
  }
  .veiled::before,
  .veiled::after {
    clip-path: polygon(0 0, calc(100% - var(--cut)) 0, 100% 50%, calc(100% - var(--cut)) 100%, 0 100%);
  }
  label:hover {
    color: var(--ink);
  }
  .real:has(:checked) {
    color: var(--on-ink);
  }
  .real:has(:checked)::before,
  .real:has(:checked)::after {
    background: var(--ink);
  }
  .veiled:has(:checked) {
    color: #fff;
  }
  .veiled:has(:checked)::before {
    background: var(--veil-solid);
  }
  .veiled:has(:checked)::after {
    background:
      linear-gradient(90deg, transparent, var(--veil-solid) 24% 76%, transparent),
      repeating-linear-gradient(-45deg, rgb(255 255 255 / 45%) 0 1.2px, transparent 1.2px 5px), var(--veil-solid);
  }
  .veiled:not(:has(:checked))::after {
    background:
      linear-gradient(90deg, var(--sheet) 78%, transparent),
      repeating-linear-gradient(-45deg, var(--veil) 0 1.2px, transparent 1.2px 5px), var(--sheet);
  }
  .switch:has(:focus-visible) {
    border-radius: 6px;
    outline: 2px solid var(--ink);
    outline-offset: 3px;
  }
</style>
