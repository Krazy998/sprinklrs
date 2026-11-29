<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { Program, ZoneConfig } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    programs: Program[];
    zones: ZoneConfig[];
    onRefresh: () => void;
  }

  let { programs, zones, onRefresh }: Props = $props();

  const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

  let name = $state('Morning Lawn');
  let cadenceType = $state<'weekly' | 'interval' | 'odd_days' | 'even_days'>('weekly');
  let daysMask = $state(0b01010101);
  let intervalDays = $state(2);
  let anchorYmd = $state(new Date().toISOString().slice(0, 10));
  let startType = $state<'fixed_time' | 'sunrise_offset' | 'sunset_offset'>('sunrise_offset');
  let hour = $state(6);
  let minute = $state(0);
  let solarOffset = $state(-15);
  let enableCycleSoak = $state(false);
  let cycleMins = $state(10);
  let soakMins = $state(15);
  let useWeather = $state(true);
  let stepDurations = $state<Record<number, number>>({ 1: 10 });
  let error = $state<string | null>(null);

  function toggleDay(bit: number) {
    daysMask = daysMask ^ (1 << bit);
  }

  async function createProgram(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    const steps = Object.entries(stepDurations)
      .filter(([, mins]) => mins > 0)
      .map(([zid, mins]) => ({ zone_id: Number(zid), duration_secs: Math.round(mins * 60) }));

    if (steps.length === 0) {
      error = 'Set duration > 0 minutes for at least one zone';
      return;
    }

    const cadence =
      cadenceType === 'weekly'
        ? { type: 'weekly', days_mask: daysMask }
        : cadenceType === 'interval'
          ? { type: 'interval', interval_days: intervalDays, anchor_ymd: anchorYmd }
          : { type: cadenceType };

    const start =
      startType === 'fixed_time'
        ? { type: 'fixed_time', hour, minute }
        : { type: startType, offset_minutes: solarOffset };

    try {
      await apiFetch('/api/programs', {
        method: 'POST',
        body: JSON.stringify({
          id: 0,
          name,
          enabled: true,
          cadence,
          start,
          cycle_soak: enableCycleSoak
            ? { cycle_secs: cycleMins * 60, soak_secs: soakMins * 60 }
            : null,
          use_weather: useWeather,
          steps,
        }),
      });
      onRefresh();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to create program';
    }
  }

  async function toggleEnabled(p: Program) {
    await apiFetch(`/api/programs/${p.id}`, {
      method: 'PUT',
      body: JSON.stringify({ ...p, enabled: !p.enabled }),
    });
    onRefresh();
  }

  async function runNow(id: number) {
    await apiFetch(`/api/programs/${id}/run`, { method: 'POST' });
    onRefresh();
  }

  async function remove(id: number) {
    await apiFetch(`/api/programs/${id}`, { method: 'DELETE' });
    onRefresh();
  }
</script>

<div class="grid gap-6 lg:grid-cols-5">
  <!-- Existing Programs -->
  <section class="space-y-3 lg:col-span-3">
    <h2 class="text-lg font-semibold">Scheduled Programs</h2>
    {#if programs.length === 0}
      <div class="rounded-xl border border-dashed border-slate-800 p-8 text-center text-sm text-slate-400">
        No programs configured yet. Create one using the builder on the right.
      </div>
    {:else}
      {#each programs as p (p.id)}
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 class="font-semibold text-slate-100">{p.name}</h3>
              <p class="text-xs text-slate-400">
                {p.cadence.type} · {p.start.type === 'fixed_time'
                  ? `${String(p.start.hour).padStart(2, '0')}:${String(p.start.minute).padStart(2, '0')}`
                  : `${p.start.type.replace('_offset', '')} (${p.start.offset_minutes >= 0 ? '+' : ''}${p.start.offset_minutes}m)`}
                {p.cycle_soak ? ` · Cycle ${p.cycle_soak.cycle_secs / 60}m / Soak ${p.cycle_soak.soak_secs / 60}m` : ''}
                {p.use_weather ? ' · ETo Scaled' : ''}
              </p>
            </div>
            <div class="flex items-center gap-2">
              <button
                onclick={() => toggleEnabled(p)}
                class="rounded-md px-2.5 py-1 text-xs font-medium {p.enabled
                  ? 'bg-emerald-500/20 text-emerald-300'
                  : 'bg-slate-800 text-slate-400'}"
              >
                {p.enabled ? 'Enabled' : 'Disabled'}
              </button>
              <button
                onclick={() => runNow(p.id)}
                class="rounded-md bg-sky-500/20 px-2.5 py-1 text-xs font-medium text-sky-300 hover:bg-sky-500/30"
              >
                Run Now
              </button>
              <button
                onclick={() => remove(p.id)}
                class="rounded-md bg-rose-500/20 px-2.5 py-1 text-xs font-medium text-rose-300 hover:bg-rose-500/30"
              >
                Delete
              </button>
            </div>
          </div>
          <div class="mt-3 flex flex-wrap gap-2">
            {#each p.steps as s}
              <span class="rounded-md border border-slate-800 bg-slate-950 px-2 py-1 text-xs text-slate-300">
                Zone {s.zone_id}: {formatDuration(s.duration_secs)}
              </span>
            {/each}
          </div>
        </div>
      {/each}
    {/if}
  </section>

  <!-- Create Program Form -->
  <form
    onsubmit={createProgram}
    class="space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 lg:col-span-2"
  >
    <h2 class="text-lg font-semibold">New Program</h2>

    {#if error}
      <div class="rounded-lg bg-rose-950/60 p-2.5 text-xs text-rose-200">{error}</div>
    {/if}

    <label class="block text-xs">
      <span class="text-slate-400">Name</span>
      <input
        type="text"
        bind:value={name}
        required
        class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
      />
    </label>

    <div class="space-y-2 text-xs">
      <span class="text-slate-400">
        Cadence
        <HelpTip text="Controls which days this program runs: specific days of the week, every N days from an anchor date, or odd/even calendar days for local water restrictions." />
      </span>
      <select
        bind:value={cadenceType}
        class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
      >
        <option value="weekly">Weekly (select days)</option>
        <option value="interval">Every N days</option>
        <option value="odd_days">Odd days</option>
        <option value="even_days">Even days</option>
      </select>

      {#if cadenceType === 'weekly'}
        <div class="flex flex-wrap gap-1.5 pt-1">
          {#each DAYS as d, idx}
            {@const active = (daysMask & (1 << idx)) !== 0}
            <button
              type="button"
              onclick={() => toggleDay(idx)}
              class="rounded-md px-2.5 py-1 text-xs font-medium {active
                ? 'bg-emerald-500 text-slate-950'
                : 'border border-slate-700 bg-slate-950 text-slate-400'}"
            >
              {d}
            </button>
          {/each}
        </div>
      {:else if cadenceType === 'interval'}
        <div class="grid grid-cols-2 gap-2 pt-1">
          <input type="number" min={1} max={30} bind:value={intervalDays} class="rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          <input type="date" bind:value={anchorYmd} class="rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </div>
      {/if}
    </div>

    <div class="space-y-2 text-xs">
      <span class="text-slate-400">
        Start Trigger
        <HelpTip text="Start at a fixed local clock time, or automatically track local sunrise/sunset with a +/- minute offset (e.g. -15 starts 15 minutes before sunrise)." />
      </span>
      <select
        bind:value={startType}
        class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
      >
        <option value="fixed_time">Fixed Time</option>
        <option value="sunrise_offset">Sunrise Offset</option>
        <option value="sunset_offset">Sunset Offset</option>
      </select>

      {#if startType === 'fixed_time'}
        <div class="grid grid-cols-2 gap-2">
          <input type="number" min={0} max={23} bind:value={hour} class="rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          <input type="number" min={0} max={59} bind:value={minute} class="rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </div>
      {:else}
        <label class="flex items-center gap-2">
          <span class="text-slate-400">Offset (min):</span>
          <input type="number" min={-180} max={180} bind:value={solarOffset} class="w-24 rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
      {/if}
    </div>

    <div class="space-y-2 text-xs">
      <label class="flex items-center gap-2">
        <input type="checkbox" bind:checked={enableCycleSoak} />
        <span>Enable Cycle-and-Soak</span>
        <HelpTip text="Splits long runs into shorter watering cycles separated by soak pauses so slopes and clay soil absorb water without runoff. Other zones in the same group can run while a zone soaks." />
      </label>
      {#if enableCycleSoak}
        <div class="grid grid-cols-2 gap-2">
          <label>
            <span class="text-slate-400">Cycle (min)</span>
            <input type="number" min={1} max={60} bind:value={cycleMins} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1" />
          </label>
          <label>
            <span class="text-slate-400">Soak (min)</span>
            <input type="number" min={1} max={120} bind:value={soakMins} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1" />
          </label>
        </div>
      {/if}
      <label class="flex items-center gap-2">
        <input type="checkbox" bind:checked={useWeather} />
        <span>Apply Smart Weather ETo Scaling & Skips</span>
        <HelpTip text="Scales this program's zone durations using daily Open-Meteo ETo % and automatically skips runs during pre-rain, freeze, or high-wind conditions. Uncheck for covered greenhouses or fixed drip lines." />
      </label>
    </div>

    <div class="space-y-1.5 text-xs">
      <span class="text-slate-400">Zone Durations (minutes)</span>
      <div class="max-h-44 space-y-1.5 overflow-y-auto pr-1">
        {#each zones.filter((z) => z.enabled && z.role === 'standard') as z}
          <div class="flex items-center justify-between gap-2 rounded border border-slate-800 bg-slate-950 px-2.5 py-1.5">
            <span>Z{z.id} · {z.name}</span>
            <input
              type="number"
              min={0}
              max={180}
              value={stepDurations[z.id] ?? 0}
              oninput={(e) => {
                stepDurations[z.id] = Number((e.currentTarget as HTMLInputElement).value);
              }}
              class="w-16 rounded border border-slate-700 bg-slate-900 px-2 py-0.5 text-right"
            />
          </div>
        {/each}
      </div>
    </div>

    <button
      type="submit"
      class="w-full rounded-lg bg-emerald-500 py-2 text-sm font-semibold text-slate-950 hover:bg-emerald-400"
    >
      Save Program
    </button>
  </form>
</div>
