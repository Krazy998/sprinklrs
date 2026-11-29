<script lang="ts">
  import { onMount } from 'svelte';

  interface ControllerStatus {
    timestamp: string;
    dry_run: boolean;
    paused: boolean;
    rain_delay_until: string | null;
    active_zones: number[];
    weather_scale_pct: number;
  }

  let status = $state<ControllerStatus | null>(null);
  let error = $state<string | null>(null);

  async function refreshStatus() {
    try {
      const res = await fetch('/api/status');
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      status = await res.json();
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : 'Unable to reach controller';
    }
  }

  onMount(() => {
    refreshStatus();
  });
</script>

<main class="mx-auto max-w-4xl px-4 py-8">
  <header class="mb-8 flex items-center justify-between border-b border-slate-800 pb-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight text-emerald-400">sprinklrs</h1>
      <p class="text-sm text-slate-400">Raspberry Pi OSPi Irrigation Controller</p>
    </div>
    {#if status?.dry_run}
      <span class="rounded-full bg-amber-500/20 px-3 py-1 text-xs font-medium text-amber-300 ring-1 ring-amber-500/40">
        Dry-Run Simulator
      </span>
    {/if}
  </header>

  {#if error}
    <div class="rounded-lg border border-rose-500/40 bg-rose-950/40 p-4 text-sm text-rose-200">
      Controller connection error: {error}
    </div>
  {:else if !status}
    <p class="text-sm text-slate-400">Connecting to controller...</p>
  {:else}
    <section class="grid gap-4 sm:grid-cols-3">
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase tracking-wider text-slate-400">Active Zones</p>
        <p class="mt-2 text-2xl font-semibold">
          {status.active_zones.length === 0 ? 'Idle' : status.active_zones.join(', ')}
        </p>
      </div>

      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase tracking-wider text-slate-400">Weather ETo Scale</p>
        <p class="mt-2 text-2xl font-semibold text-sky-400">{status.weather_scale_pct}%</p>
      </div>

      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase tracking-wider text-slate-400">Queue State</p>
        <p class="mt-2 text-2xl font-semibold">{status.paused ? 'Paused' : 'Ready'}</p>
      </div>
    </section>
  {/if}
</main>
