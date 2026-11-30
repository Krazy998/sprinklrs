<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { ControllerSnapshot, ZoneCategory, ZoneConfig } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    snapshot: ControllerSnapshot;
    zones: ZoneConfig[];
    onRefresh: () => void;
  }

  let { snapshot, zones, onRefresh }: Props = $props();

  const CATEGORY_META: Record<ZoneCategory, { label: string; icon: string; cls: string }> = {
    lawn: { label: 'Lawn', icon: '🌿', cls: 'bg-emerald-500/15 text-emerald-300' },
    drip: { label: 'Drip', icon: '💧', cls: 'bg-cyan-500/15 text-cyan-300' },
    garden: { label: 'Garden', icon: '🌺', cls: 'bg-pink-500/15 text-pink-300' },
    veggies: { label: 'Veggies', icon: '🥕', cls: 'bg-amber-500/15 text-amber-300' },
    trees: { label: 'Trees', icon: '🌳', cls: 'bg-lime-500/15 text-lime-300' },
    other: { label: 'Other', icon: '🚿', cls: 'bg-slate-800 text-slate-300' },
  };

  let quickRunMins = $state(5);
  let walkTestMins = $state(2);
  let manualScale = $state(100);
  let showRunOnce = $state(false);
  let runOnceMins = $state<Record<number, number>>({});
  let simRain = $state(false);
  let simSoil = $state(false);
  let simFlow = $state(0);
  let actionError = $state<string | null>(null);

  function formatWeatherDecision(d: ControllerSnapshot['weather_decision']): string {
    if (d.type === 'run_scaled') return 'ETo scaled';
    if (d.type === 'skip_recent_rain') {
      return `Skipped: previous rain (${(d.past_rain_mm_tenths / 10).toFixed(1)} mm / 48h)`;
    }
    if (d.type === 'skip_pre_rain') return 'Skipped: pre-rain forecast';
    if (d.type === 'skip_freeze') return 'Skipped: freeze guard';
    return 'Skipped: high wind guard';
  }

  $effect(() => {
    manualScale = snapshot.manual_water_scale_pct ?? 100;
  });

  async function applyWaterScale(pct: number) {
    manualScale = pct;
    await runAction(() =>
      apiFetch('/api/settings/water-scale', {
        method: 'PUT',
        body: JSON.stringify({ scale_pct: pct }),
      })
    );
  }

  async function submitRunOnce() {
    const steps = Object.entries(runOnceMins)
      .filter(([, mins]) => mins > 0)
      .map(([zid, mins]) => ({ zone_id: Number(zid), duration_secs: Math.round(mins * 60) }));
    if (steps.length === 0) {
      actionError = 'Enter duration > 0 minutes for at least one zone in the run-once sequence';
      return;
    }
    await runAction(async () => {
      await apiFetch('/api/queue/run-once', {
        method: 'POST',
        body: JSON.stringify({ steps }),
      });
      runOnceMins = {};
      showRunOnce = false;
    });
  }

  async function runAction(fn: () => Promise<unknown>) {
    actionError = null;
    try {
      await fn();
      onRefresh();
    } catch (e) {
      actionError = e instanceof Error ? e.message : 'Action failed';
    }
  }

  function queueItemFor(zoneId: number) {
    return snapshot.queue.find((q) => q.zone_id === zoneId);
  }

  let standardZones = $derived(zones.filter((z) => z.enabled && z.role === 'standard'));
  let auxiliaryValves = $derived(zones.filter((z) => z.enabled && z.role !== 'standard'));
  let activeStandardZones = $derived(
    snapshot.active_zones.filter((id) => {
      const z = zones.find((item) => item.id === id);
      return !z || z.role === 'standard';
    })
  );
</script>

<div class="space-y-6">
  {#if actionError}
    <div class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200">
      {actionError}
    </div>
  {/if}

  {#if snapshot.last_safety_trip || snapshot.leak_alarm}
    <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-rose-500/50 bg-rose-950/60 p-4">
      <div>
        <p class="text-sm font-semibold text-rose-300">Safety Alarm Triggered</p>
        <p class="text-xs text-rose-200/80">
          {snapshot.last_safety_trip ?? 'Flow leak or burst anomaly detected'}
        </p>
      </div>
      <button
        onclick={() => runAction(() => apiFetch('/api/queue/clear-alarms', { method: 'POST' }))}
        class="rounded-lg bg-rose-500 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-400"
      >
        Acknowledge & Clear
      </button>
    </div>
  {/if}

  {#if snapshot.next_scheduled_run}
    {@const next = snapshot.next_scheduled_run}
    <div
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border px-4 py-3 text-xs {next.skipped
        ? 'border-amber-500/40 bg-amber-950/30 text-amber-100'
        : 'border-emerald-500/30 bg-emerald-950/20 text-emerald-100'}"
    >
      <div class="flex flex-wrap items-center gap-2">
        <span
          class="rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide {next.skipped
            ? 'bg-amber-500/20 text-amber-300'
            : 'bg-emerald-500/20 text-emerald-300'}"
        >
          {next.skipped ? 'Next Run Skipped' : 'Next Scheduled Run'}
        </span>
        <span class="font-semibold">{next.program_name}</span>
        <span class="text-slate-300">
          · {next.weekday} {next.date.slice(5)} at <span class="font-mono">{next.start_time_local}</span>
          ({formatDuration(next.duration_secs)} · Z{next.zones.join(', Z')})
        </span>
      </div>
      {#if next.skipped && next.skip_reason}
        <span class="font-medium text-amber-300">{next.skip_reason}</span>
      {/if}
    </div>
  {/if}

  <!-- Telemetry Summary Strip -->
  <section class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
    <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
      <p class="text-xs uppercase tracking-wider text-slate-400">Active Valves</p>
      <p class="mt-1 text-2xl font-bold text-emerald-400">
        {#if activeStandardZones.length > 0}
          {activeStandardZones.map((z) => `Z${z}`).join(', ')}
        {:else if snapshot.active_zones.length > 0}
          Pre-open
        {:else}
          Idle
        {/if}
      </p>
      <p class="mt-1 text-xs text-slate-400">{snapshot.queue.length} queued</p>
      {#if auxiliaryValves.length > 0}
        <div class="mt-2 flex flex-wrap gap-1.5">
          {#each auxiliaryValves as aux (aux.id)}
            {@const auxOpen = snapshot.active_zones.includes(aux.id)}
            {@const isPump = aux.role === 'pump_start'}
            <span
              class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium {auxOpen
                ? 'bg-emerald-500/20 text-emerald-300 ring-1 ring-emerald-500/40'
                : 'bg-slate-800/90 text-slate-400'}"
              title="{aux.name} (Station Z{aux.id}) — controlled automatically whenever a zone runs"
            >
              <span class="h-1.5 w-1.5 rounded-full {auxOpen ? 'bg-emerald-400' : 'bg-slate-500'}"></span>
              {isPump ? 'Pump' : 'Master'} Z{aux.id}: {auxOpen ? (isPump ? 'ON' : 'OPEN') : isPump ? 'Off' : 'Closed'}
            </span>
          {/each}
        </div>
      {/if}
    </div>

    <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
      <p class="text-xs uppercase tracking-wider text-slate-400">
        Weather ETo Scale
        <HelpTip text="Today's automatic watering percentage computed from Open-Meteo FAO-56 evapotranspiration (ETo), past 48h rainfall credit, and active weather guards (pre-rain, freeze, wind, heatwave)." />
      </p>
      <p
        class="mt-1 text-2xl font-bold {snapshot.weather_decision.type === 'run_scaled'
          ? 'text-sky-400'
          : 'text-amber-400'}"
      >
        {snapshot.weather_scale_pct}%
      </p>
      <p
        class="mt-1 text-xs {snapshot.weather_decision.type === 'skip_recent_rain'
          ? 'font-medium text-amber-300'
          : 'text-slate-400'}"
      >
        {formatWeatherDecision(snapshot.weather_decision)}
      </p>
      {#if snapshot.past_rain_48h_mm > 0 && snapshot.weather_decision.type !== 'skip_recent_rain'}
        <p class="mt-0.5 text-[11px] text-slate-500">
          Past 48h rain: {snapshot.past_rain_48h_mm.toFixed(1)} mm
        </p>
      {/if}
    </div>

    <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
      <p class="text-xs uppercase tracking-wider text-slate-400">Live Flow & Sensors</p>
      {#if snapshot.flow_sensor_enabled}
        <p class="mt-1 text-2xl font-bold text-cyan-300">{snapshot.flow_rate_lpm.toFixed(1)} L/min</p>
      {:else}
        <p class="mt-1 text-2xl font-bold text-slate-500">Disabled</p>
      {/if}
      <p class="mt-1 text-xs text-slate-400">
        Rain:
        {#if !snapshot.rain_sensor_enabled}
          <span class="text-slate-500">Disabled</span>
        {:else if snapshot.rain_sensor_active}
          <span class="font-semibold text-amber-300">WET</span>
        {:else}
          <span class="text-slate-200">Dry</span>
        {/if}
        · Soil:
        {#if !snapshot.soil_sensor_enabled}
          <span class="text-slate-500">Disabled</span>
        {:else if snapshot.soil_wet}
          <span class="font-semibold text-amber-300">WET</span>
        {:else}
          <span class="text-slate-200">Normal</span>
        {/if}
      </p>
    </div>

    <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
      <p class="text-xs uppercase tracking-wider text-slate-400">Controller State</p>
      <p
        class="mt-1 text-2xl font-bold {snapshot.paused || snapshot.blackout_active
          ? 'text-amber-400'
          : 'text-slate-100'}"
      >
        {snapshot.paused
          ? 'Paused'
          : snapshot.rain_delay_until
            ? 'Rain Delay'
            : snapshot.blackout_active
              ? 'Blackout'
              : 'Running'}
      </p>
      <p class="mt-1 text-xs text-slate-400">
        {snapshot.rain_delay_until
          ? `Until ${new Date(snapshot.rain_delay_until).toLocaleString()}`
          : snapshot.blackout_active
            ? 'Scheduled starts blocked (manual OK)'
            : 'Ready'}
      </p>
    </div>
  </section>

  <!-- Quick Queue, Water Scale & Rain Delay Bar -->
  <section class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/60 p-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap items-center gap-2">
        <button
          onclick={() =>
            runAction(() =>
              apiFetch(snapshot.paused ? '/api/queue/resume' : '/api/queue/pause', { method: 'POST' })
            )
          }
          class="rounded-lg border px-3 py-1.5 text-xs font-medium {snapshot.paused
            ? 'border-amber-500/60 bg-amber-500/20 text-amber-200 hover:bg-amber-500/30'
            : 'border-slate-700 bg-slate-800 hover:bg-slate-700'}"
          title="Standby / Pause persists across reboots"
        >
          {snapshot.paused ? 'Resume Standby' : 'Standby / Pause'}
        </button>
        <button
          onclick={() => runAction(() => apiFetch('/api/queue/skip', { method: 'POST' }))}
          disabled={snapshot.queue.length === 0}
          class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700 disabled:opacity-40"
        >
          Skip Current
        </button>
        <button
          onclick={() => (showRunOnce = !showRunOnce)}
          class="rounded-lg border px-3 py-1.5 text-xs font-medium transition {showRunOnce
            ? 'border-sky-500/60 bg-sky-500/20 text-sky-200'
            : 'border-slate-700 bg-slate-800 text-slate-200 hover:bg-slate-700'}"
        >
          {showRunOnce ? 'Close Run-Once' : 'Run-Once Sequence'}
        </button>
        <div class="flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800/80 px-2 py-1 text-xs">
          <button
            onclick={() =>
              runAction(() =>
                apiFetch('/api/queue/walk-test', {
                  method: 'POST',
                  body: JSON.stringify({ duration_secs: walkTestMins * 60 }),
                })
              )
            }
            class="font-medium text-emerald-300 hover:text-emerald-200"
            title="Queue every enabled standard zone in sequence for head inspection"
          >
            Walk-Test All
          </button>
          <select
            bind:value={walkTestMins}
            aria-label="Walk-test minutes per zone"
            class="rounded border border-slate-700 bg-slate-950 px-1 py-0.5 text-[11px] text-slate-200"
          >
            {#each [1, 2, 3, 5] as m}
              <option value={m}>{m}m</option>
            {/each}
          </select>
        </div>
        <div class="ml-1 flex items-center gap-1.5 text-xs text-slate-400">
          <span>
            Rain Delay
            <HelpTip text="Temporarily inhibits all scheduled programs for the selected duration. Manual quick-runs from the Dashboard still work." />
            :
          </span>
          {#each [0, 24, 48, 72] as hrs}
            <button
              onclick={() =>
                runAction(() =>
                  apiFetch('/api/queue/rain-delay', {
                    method: 'POST',
                    body: JSON.stringify({ hours: hrs }),
                  })
                )
              }
              class="rounded-md border border-slate-700 bg-slate-950 px-2 py-1 text-xs hover:border-sky-500 hover:text-sky-300"
            >
              {hrs === 0 ? 'Off' : `${hrs}h`}
            </button>
          {/each}
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-4 text-xs">
        <div class="flex items-center gap-2">
          <span class="text-slate-400">
            Water Scale
            <HelpTip text="Global seasonal/manual watering multiplier (10%–200%). Multiplies on top of Open-Meteo ETo when weather is enabled, or acts as a direct seasonal slider when weather is disabled." />
            :
          </span>
          <input
            type="range"
            min={10}
            max={200}
            step={5}
            bind:value={manualScale}
            onchange={() => applyWaterScale(manualScale)}
            class="w-24 accent-emerald-400"
          />
          <span class="w-10 font-mono font-semibold {manualScale === 100 ? 'text-slate-200' : 'text-emerald-300'}">
            {manualScale}%
          </span>
          {#if manualScale !== 100}
            <button
              onclick={() => applyWaterScale(100)}
              class="rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-[10px] text-slate-300 hover:border-emerald-500"
            >
              Reset
            </button>
          {/if}
        </div>

        <div class="flex items-center gap-1.5">
          <span class="text-slate-400">Quick-run:</span>
          <input
            type="number"
            min={1}
            max={120}
            bind:value={quickRunMins}
            class="w-16 rounded-md border border-slate-700 bg-slate-950 px-2 py-1 text-center text-xs"
          />
          <span class="text-slate-400">min</span>
        </div>
      </div>
    </div>

    {#if showRunOnce}
      <div class="space-y-3 rounded-lg border border-sky-500/30 bg-slate-950/70 p-4 text-xs">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="font-semibold text-sky-300">Manual Run-Once Sequence</h3>
            <p class="text-[11px] text-slate-400">
              Enter minutes for any zones you want to queue once in sequence without creating a saved program.
            </p>
          </div>
          <div class="flex gap-2">
            <button
              type="button"
              onclick={() => (runOnceMins = {})}
              class="rounded-md border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs text-slate-300 hover:bg-slate-800"
            >
              Clear
            </button>
            <button
              type="button"
              onclick={submitRunOnce}
              class="rounded-md bg-sky-500 px-3 py-1 text-xs font-semibold text-slate-950 hover:bg-sky-400"
            >
              Start Sequence
            </button>
          </div>
        </div>
        <div class="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
          {#each zones.filter((z) => z.enabled && z.role === 'standard') as z (z.id)}
            <label class="flex items-center justify-between gap-2 rounded border border-slate-800 bg-slate-900/80 px-2.5 py-1.5">
              <span class="truncate text-slate-200">Z{z.id} · {z.name}</span>
              <div class="flex items-center gap-1">
                <input
                  type="number"
                  min={0}
                  max={180}
                  value={runOnceMins[z.id] ?? 0}
                  oninput={(e) => {
                    runOnceMins[z.id] = Number((e.currentTarget as HTMLInputElement).value);
                  }}
                  class="w-14 rounded border border-slate-700 bg-slate-950 px-1.5 py-0.5 text-right"
                />
                <span class="text-slate-500">m</span>
              </div>
            </label>
          {/each}
        </div>
      </div>
    {/if}
  </section>

  <!-- Zones Grid (enabled irrigation zones; Master Valve & Pump Start are shown in Active Valves above) -->
  {#if standardZones.length === 0}
    <section class="rounded-xl border border-dashed border-slate-800 p-8 text-center text-sm text-slate-400">
      No standard irrigation zones are currently enabled. Enable zones in the <strong>Settings</strong> tab.
    </section>
  {:else}
    <section class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
      {#each standardZones as z (z.id)}
      {@const active = snapshot.active_zones.includes(z.id)}
      {@const qItem = queueItemFor(z.id)}
      {@const cat = CATEGORY_META[z.category ?? 'lawn'] ?? CATEGORY_META.lawn}
      <div
        class="rounded-xl border p-4 transition {active
          ? 'border-emerald-500/70 bg-emerald-950/30 shadow-lg shadow-emerald-950/40'
          : 'border-slate-800 bg-slate-900/70'}"
      >
        <div class="flex items-start justify-between gap-2">
          <div>
            <p class="text-xs font-medium text-slate-400">Zone {z.id} · Group {z.group_id}</p>
            <h3 class="font-semibold text-slate-100">{z.name}</h3>
            <div class="mt-1 flex flex-wrap items-center gap-1">
              <span class="rounded-full px-1.5 py-0.5 text-[10px] font-medium {cat.cls}">
                {cat.icon} {cat.label}
              </span>
              {#if z.ignore_weather}
                <span class="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-400" title="Ignores weather ETo scaling & skips">
                  Fixed
                </span>
              {/if}
              {#if z.ignore_rain_sensor}
                <span class="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-400" title="Ignores physical rain/soil sensor">
                  No Rain Sensor
                </span>
              {/if}
            </div>
          </div>
          {#if active}
            <span class="rounded-full bg-emerald-500/20 px-2 py-0.5 text-[10px] font-semibold text-emerald-300">
              OPEN
            </span>
          {:else if qItem?.state === 'soaking'}
            <span class="rounded-full bg-amber-500/20 px-2 py-0.5 text-[10px] font-semibold text-amber-300">
              SOAK {formatDuration(qItem.soak_remaining_secs)}
            </span>
          {:else if qItem}
            <span class="rounded-full bg-sky-500/20 px-2 py-0.5 text-[10px] font-semibold text-sky-300">
              QUEUED
            </span>
          {/if}
        </div>

        {#if qItem}
          <div class="mt-3">
            <div class="flex justify-between text-xs text-slate-300">
              <span>Remaining</span>
              <span class="font-mono">{formatDuration(qItem.remaining_secs)}</span>
            </div>
            <div class="mt-1 h-1.5 overflow-hidden rounded-full bg-slate-800">
              <div
                class="h-full bg-emerald-400 transition-all"
                style="width: {Math.max(4, Math.round((qItem.remaining_secs / Math.max(1, qItem.total_secs)) * 100))}%"
              ></div>
            </div>
          </div>
        {/if}

        <div class="mt-4 flex gap-2">
          {#if active || qItem}
            <button
              onclick={() => runAction(() => apiFetch(`/api/zones/${z.id}/stop`, { method: 'POST' }))}
              class="flex-1 rounded-lg bg-rose-500/20 px-3 py-1.5 text-xs font-semibold text-rose-300 ring-1 ring-rose-500/40 hover:bg-rose-500/30"
            >
              Stop
            </button>
          {:else}
            <button
              disabled={!z.enabled}
              onclick={() =>
                runAction(() =>
                  apiFetch(`/api/zones/${z.id}/run`, {
                    method: 'POST',
                    body: JSON.stringify({ duration_secs: quickRunMins * 60 }),
                  })
                )
              }
              class="flex-1 rounded-lg bg-emerald-500/20 px-3 py-1.5 text-xs font-semibold text-emerald-300 ring-1 ring-emerald-500/40 hover:bg-emerald-500/30 disabled:opacity-40"
            >
              Run {quickRunMins}m
            </button>
          {/if}
        </div>
      </div>
    {/each}
    </section>
  {/if}

  <!-- Dry-Run Simulator Controls -->
  {#if snapshot.dry_run}
    <section class="rounded-xl border border-amber-500/30 bg-amber-950/20 p-4">
      <div class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h3 class="text-sm font-semibold text-amber-300">Dry-Run Hardware Sensor Simulator</h3>
          <p class="text-xs text-amber-200/70">Inject synthetic GPIO rain, soil moisture, or flow meter L/min (test leak/burst cutoffs)</p>
        </div>
        <div class="flex flex-wrap items-center gap-4 text-xs">
          <label class="flex items-center gap-1.5">
            <input type="checkbox" bind:checked={simRain} /> Rain Sensor
          </label>
          <label class="flex items-center gap-1.5">
            <input type="checkbox" bind:checked={simSoil} /> Soil Wet
          </label>
          <label class="flex items-center gap-1.5">
            <span>Flow (L/min):</span>
            <input
              type="number"
              min={0}
              max={200}
              step={0.5}
              bind:value={simFlow}
              class="w-20 rounded border border-slate-700 bg-slate-950 px-2 py-1"
            />
          </label>
          <button
            onclick={() =>
              runAction(() =>
                apiFetch('/api/sensors/simulate', {
                  method: 'POST',
                  body: JSON.stringify({
                    rain_detected: simRain,
                    soil_wet: simSoil,
                    flow_rate_lpm: simFlow,
                  }),
                })
              )
            }
            class="rounded-lg bg-amber-500 px-3 py-1.5 font-semibold text-slate-950 hover:bg-amber-400"
          >
            Apply Sim
          </button>
        </div>
      </div>
    </section>
  {/if}
</div>
