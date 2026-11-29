<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { ControllerSnapshot, ZoneConfig } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    snapshot: ControllerSnapshot;
    zones: ZoneConfig[];
    onRefresh: () => void;
  }

  let { snapshot, zones, onRefresh }: Props = $props();

  let quickRunMins = $state(5);
  let simRain = $state(false);
  let simSoil = $state(false);
  let simFlow = $state(0);
  let actionError = $state<string | null>(null);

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

  <!-- Telemetry Summary Strip -->
  <section class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
    <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
      <p class="text-xs uppercase tracking-wider text-slate-400">Active Valves</p>
      <p class="mt-1 text-2xl font-bold text-emerald-400">
        {snapshot.active_zones.length === 0 ? 'Idle' : snapshot.active_zones.map((z) => `Z${z}`).join(', ')}
      </p>
      <p class="mt-1 text-xs text-slate-400">{snapshot.queue.length} queued</p>
    </div>

    <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
      <p class="text-xs uppercase tracking-wider text-slate-400">
        Weather ETo Scale
        <HelpTip text="Today's automatic watering percentage computed from Open-Meteo FAO-56 evapotranspiration (ETo) and active weather guards (pre-rain, freeze, wind, heatwave)." />
      </p>
      <p class="mt-1 text-2xl font-bold text-sky-400">{snapshot.weather_scale_pct}%</p>
      <p class="mt-1 text-xs text-slate-400">{snapshot.weather_decision.type.replaceAll('_', ' ')}</p>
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
      <p class="mt-1 text-2xl font-bold {snapshot.paused ? 'text-amber-400' : 'text-slate-100'}">
        {snapshot.paused ? 'Paused' : snapshot.rain_delay_until ? 'Rain Delay' : 'Running'}
      </p>
      <p class="mt-1 text-xs text-slate-400">
        {snapshot.rain_delay_until ? `Until ${new Date(snapshot.rain_delay_until).toLocaleString()}` : 'Ready'}
      </p>
    </div>
  </section>

  <!-- Quick Queue & Rain Delay Bar -->
  <section class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-900/60 p-4">
    <div class="flex flex-wrap items-center gap-2">
      <button
        onclick={() =>
          runAction(() =>
            apiFetch(snapshot.paused ? '/api/queue/resume' : '/api/queue/pause', { method: 'POST' })
          )
        }
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700"
      >
        {snapshot.paused ? 'Resume Queue' : 'Pause Queue'}
      </button>
      <button
        onclick={() => runAction(() => apiFetch('/api/queue/skip', { method: 'POST' }))}
        disabled={snapshot.queue.length === 0}
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700 disabled:opacity-40"
      >
        Skip Current
      </button>
      <div class="ml-2 flex items-center gap-1.5 text-xs text-slate-400">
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

    <div class="flex items-center gap-2 text-xs">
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
  </section>

  <!-- Zones Grid (only enabled zones) -->
  {#if zones.filter((z) => z.enabled).length === 0}
    <section class="rounded-xl border border-dashed border-slate-800 p-8 text-center text-sm text-slate-400">
      No zones are currently enabled. Enable zones in the <strong>Settings</strong> tab.
    </section>
  {:else}
    <section class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
      {#each zones.filter((z) => z.enabled) as z (z.id)}
      {@const active = snapshot.active_zones.includes(z.id)}
      {@const qItem = queueItemFor(z.id)}
      <div
        class="rounded-xl border p-4 transition {active
          ? 'border-emerald-500/70 bg-emerald-950/30 shadow-lg shadow-emerald-950/40'
          : 'border-slate-800 bg-slate-900/70'}"
      >
        <div class="flex items-start justify-between gap-2">
          <div>
            <p class="text-xs font-medium text-slate-400">Zone {z.id} · Group {z.group_id}</p>
            <h3 class="font-semibold text-slate-100">{z.name}</h3>
          </div>
          {#if z.role !== 'standard'}
            <span class="rounded-full bg-indigo-500/20 px-2 py-0.5 text-[10px] font-medium text-indigo-300">
              {z.role === 'master_valve' ? 'Master' : 'Pump'}
            </span>
          {:else if active}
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

        {#if z.role === 'standard'}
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
        {/if}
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
