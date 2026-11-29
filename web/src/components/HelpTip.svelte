<script lang="ts">
  interface Props {
    text: string;
  }

  let { text }: Props = $props();

  let open = $state(false);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let posX = $state(0);
  let posY = $state(0);
  let placeBelow = $state(false);

  function show() {
    if (!triggerEl) return;
    const rect = triggerEl.getBoundingClientRect();
    const tooltipW = 260;
    const centerX = rect.left + rect.width / 2;
    const clampedX = Math.max(tooltipW / 2 + 12, Math.min(window.innerWidth - tooltipW / 2 - 12, centerX));
    posX = clampedX;
    if (rect.top < 110) {
      placeBelow = true;
      posY = rect.bottom + 8;
    } else {
      placeBelow = false;
      posY = rect.top - 8;
    }
    open = true;
  }

  function hide() {
    open = false;
  }
</script>

<span class="relative inline-flex items-center align-middle">
  <button
    bind:this={triggerEl}
    type="button"
    aria-label={text}
    onmouseenter={show}
    onmouseleave={hide}
    onfocus={show}
    onblur={hide}
    onclick={() => (open ? hide() : show())}
    class="ml-1 inline-flex h-4 w-4 cursor-help items-center justify-center rounded-full border border-slate-600/80 bg-slate-800/90 text-[10px] font-bold leading-none text-slate-300 transition hover:border-emerald-400 hover:text-emerald-300 focus:border-emerald-400 focus:outline-none"
  >
    ?
  </button>

  {#if open}
    <div
      role="tooltip"
      style="left: {posX}px; top: {posY}px; transform: translate(-50%, {placeBelow ? '0%' : '-100%'});"
      class="pointer-events-none fixed z-50 w-64 rounded-lg border border-slate-700 bg-slate-950/95 px-3 py-2 text-left text-[11px] font-normal leading-relaxed normal-case tracking-normal text-slate-200 shadow-2xl"
    >
      {text}
    </div>
  {/if}
</span>
