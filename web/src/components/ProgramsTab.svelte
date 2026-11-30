<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { Program, ScheduleCadence, StartTrigger, ZoneConfig } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    programs: Program[];
    zones: ZoneConfig[];
    onRefresh: () => void;
  }

  let { programs, zones, onRefresh }: Props = $props();

  const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

  interface ExtraStartDraft {
    type: 'fixed_time' | 'sunrise_offset' | 'sunset_offset';
    hour: number;
    minute: number;
    offset_minutes: number;
  }

  let editingId = $state<number | null>(null);
  let editingEnabled = $state(true);
  let name = $state('Morning Lawn');
  let cadenceType = $state<'weekly' | 'interval' | 'odd_days' | 'even_days'>('weekly');
  let daysMask = $state(0b01010101);
  let intervalDays = $state(2);
  let anchorYmd = $state(new Date().toISOString().slice(0, 10));
  let startType = $state<'fixed_time' | 'sunrise_offset' | 'sunset_offset'>('sunrise_offset');
  let hour = $state(6);
  let minute = $state(0);
  let solarOffset = $state(-15);
  let extraStarts = $state<ExtraStartDraft[]>([]);
  let enableRepeat = $state(false);
  let repeatCount = $state(2);
  let repeatIntervalMins = $state(180);
  let enableCycleSoak = $state(false);
  let cycleMins = $state(10);
  let soakMins = $state(15);
  let useWeather = $state(true);
  let stepDurations = $state<Record<number, number>>({ 1: 10 });
  let error = $state<string | null>(null);

  function formatStartTrigger(st: StartTrigger): string {
    if (st.type === 'fixed_time') {
      return `${String(st.hour).padStart(2, '0')}:${String(st.minute).padStart(2, '0')}`;
    }
    return `${st.type.replace('_offset', '')} (${st.offset_minutes >= 0 ? '+' : ''}${st.offset_minutes}m)`;
  }

  function formatCadenceLabel(c: ScheduleCadence): string {
    if (c.type === 'weekly') {
      if (c.days_mask === 0b1111111) return 'Every day';
      const selected = DAYS.filter((_, idx) => (c.days_mask & (1 << idx)) !== 0);
      return selected.length > 0 ? selected.join(', ') : 'No days selected';
    }
    if (c.type === 'interval') {
      return `Every ${c.interval_days} day${c.interval_days === 1 ? '' : 's'} (from ${c.anchor_ymd})`;
    }
    if (c.type === 'odd_days') return 'Odd calendar days';
    return 'Even calendar days';
  }

  function zoneLabel(zoneId: number): string {
    const z = zones.find((item) => item.id === zoneId);
    return z ? `Z${zoneId} · ${z.name}` : `Zone ${zoneId}`;
  }

  function addExtraStart() {
    extraStarts = [...extraStarts, { type: 'fixed_time', hour: 17, minute: 0, offset_minutes: 0 }];
  }

  function removeExtraStart(idx: number) {
    extraStarts = extraStarts.filter((_, i) => i !== idx);
  }

  function resetForm() {
    editingId = null;
    editingEnabled = true;
    name = 'Morning Lawn';
    cadenceType = 'weekly';
    daysMask = 0b01010101;
    intervalDays = 2;
    anchorYmd = new Date().toISOString().slice(0, 10);
    startType = 'sunrise_offset';
    hour = 6;
    minute = 0;
    solarOffset = -15;
    extraStarts = [];
    enableRepeat = false;
    repeatCount = 2;
    repeatIntervalMins = 180;
    enableCycleSoak = false;
    cycleMins = 10;
    soakMins = 15;
    useWeather = true;
    stepDurations = { 1: 10 };
    error = null;
  }

  function startEdit(p: Program) {
    error = null;
    editingId = p.id;
    editingEnabled = p.enabled;
    name = p.name;

    cadenceType = p.cadence.type;
    if (p.cadence.type === 'weekly') {
      daysMask = p.cadence.days_mask;
    } else if (p.cadence.type === 'interval') {
      intervalDays = p.cadence.interval_days;
      anchorYmd = p.cadence.anchor_ymd;
    }

    startType = p.start.type;
    if (p.start.type === 'fixed_time') {
      hour = p.start.hour;
      minute = p.start.minute;
    } else {
      solarOffset = p.start.offset_minutes;
    }

    extraStarts = (p.extra_starts ?? []).map((st) =>
      st.type === 'fixed_time'
        ? { type: 'fixed_time', hour: st.hour, minute: st.minute, offset_minutes: 0 }
        : { type: st.type, hour: 17, minute: 0, offset_minutes: st.offset_minutes }
    );

    if (p.repeat && p.repeat.count > 0) {
      enableRepeat = true;
      repeatCount = p.repeat.count;
      repeatIntervalMins = p.repeat.interval_minutes;
    } else {
      enableRepeat = false;
    }

    if (p.cycle_soak) {
      enableCycleSoak = true;
      cycleMins = Math.max(1, Math.round(p.cycle_soak.cycle_secs / 60));
      soakMins = Math.max(1, Math.round(p.cycle_soak.soak_secs / 60));
    } else {
      enableCycleSoak = false;
    }

    useWeather = p.use_weather;
    const nextSteps: Record<number, number> = {};
    for (const s of p.steps) {
      nextSteps[s.zone_id] = Math.round((s.duration_secs / 60) * 10) / 10;
    }
    stepDurations = nextSteps;
  }

  function toggleDay(bit: number) {
    daysMask = daysMask ^ (1 << bit);
  }

  async function saveProgram(e: SubmitEvent) {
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

    const extra_starts: StartTrigger[] = extraStarts.map((es) =>
      es.type === 'fixed_time'
        ? { type: 'fixed_time', hour: es.hour, minute: es.minute }
        : { type: es.type, offset_minutes: es.offset_minutes }
    );

    const payload = {
      id: editingId ?? 0,
      name,
      enabled: editingId !== null ? editingEnabled : true,
      cadence,
      start,
      extra_starts,
      repeat: enableRepeat
        ? { count: Math.max(1, repeatCount), interval_minutes: Math.max(5, repeatIntervalMins) }
        : null,
      cycle_soak: enableCycleSoak
        ? { cycle_secs: cycleMins * 60, soak_secs: soakMins * 60 }
        : null,
      use_weather: useWeather,
      steps,
    };

    try {
      if (editingId !== null) {
        await apiFetch(`/api/programs/${editingId}`, {
          method: 'PUT',
          body: JSON.stringify(payload),
        });
        resetForm();
      } else {
        await apiFetch('/api/programs', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
      }
      onRefresh();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to save program';
    }
  }

  async function toggleEnabled(p: Program) {
    await apiFetch(`/api/programs/${p.id}`, {
      method: 'PUT',
      body: JSON.stringify({ ...p, enabled: !p.enabled }),
    });
    if (editingId === p.id) {
      editingEnabled = !p.enabled;
    }
    onRefresh();
  }

  async function runNow(id: number) {
    await apiFetch(`/api/programs/${id}/run`, { method: 'POST' });
    onRefresh();
  }

  async function remove(id: number) {
    await apiFetch(`/api/programs/${id}`, { method: 'DELETE' });
    if (editingId === id) {
      resetForm();
    }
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
        <div
          class="rounded-xl border bg-slate-900/70 p-4 transition {editingId === p.id
            ? 'border-sky-500/70 ring-1 ring-sky-500/30'
            : 'border-slate-800'}"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 class="font-semibold text-slate-100">{p.name}</h3>
              <p class="text-xs text-slate-400">
                {formatStartTrigger(p.start)}
                {(p.extra_starts ?? []).length > 0
                  ? ` + ${(p.extra_starts ?? []).map(formatStartTrigger).join(', ')}`
                  : ''}
                {p.repeat && p.repeat.count > 0
                  ? ` · Repeat ×${p.repeat.count} every ${p.repeat.interval_minutes}m`
                  : ''}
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
                onclick={() => startEdit(p)}
                class="rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs font-medium text-slate-200 hover:border-sky-500 hover:text-sky-300"
              >
                {editingId === p.id ? 'Editing' : 'Edit'}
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

          <!-- Active Run Days / Cadence -->
          <div class="mt-2.5 flex flex-wrap items-center gap-1.5">
            {#if p.cadence.type === 'weekly'}
              {#each DAYS as d, idx}
                {@const active = (p.cadence.days_mask & (1 << idx)) !== 0}
                <span
                  class="rounded border px-2 py-0.5 text-[11px] font-medium {active
                    ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300'
                    : 'border-slate-800/80 bg-slate-950/60 text-slate-600'}"
                >
                  {d}
                </span>
              {/each}
            {:else}
              <span class="rounded border border-sky-500/30 bg-sky-500/10 px-2 py-0.5 text-[11px] font-medium text-sky-300">
                {formatCadenceLabel(p.cadence)}
              </span>
            {/if}
          </div>

          <div class="mt-2.5 flex flex-wrap gap-2">
            {#each p.steps as s}
              <span class="rounded-md border border-slate-800 bg-slate-950 px-2 py-1 text-xs text-slate-300">
                {zoneLabel(s.zone_id)}: {formatDuration(s.duration_secs)}
              </span>
            {/each}
          </div>
        </div>
      {/each}
    {/if}
  </section>

  <!-- Create / Edit Program Form -->
  <form
    onsubmit={saveProgram}
    class="space-y-4 rounded-xl border bg-slate-900/70 p-5 lg:col-span-2 {editingId !== null
      ? 'border-sky-500/60'
      : 'border-slate-800'}"
  >
    <div class="flex items-center justify-between gap-2">
      <h2 class="text-lg font-semibold">
        {editingId !== null ? 'Edit Program' : 'New Program'}
      </h2>
      {#if editingId !== null}
        <button
          type="button"
          onclick={resetForm}
          class="rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs font-medium text-slate-300 hover:bg-slate-700"
        >
          Cancel
        </button>
      {/if}
    </div>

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

      <!-- Additional Start Times -->
      <div class="space-y-1.5 pt-1">
        <div class="flex items-center justify-between">
          <span class="text-slate-400">
            Additional Start Times
            <HelpTip text="Optional extra times this program should run on the same scheduled day (for example, morning + late afternoon)." />
          </span>
          <button
            type="button"
            onclick={addExtraStart}
            class="rounded border border-slate-700 bg-slate-800 px-2 py-0.5 text-[11px] font-medium text-sky-300 hover:bg-slate-700"
          >
            + Add Start
          </button>
        </div>
        {#each extraStarts as es, idx}
          <div class="flex flex-wrap items-center gap-1.5 rounded border border-slate-800 bg-slate-950 p-2">
            <select
              bind:value={es.type}
              class="rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs"
            >
              <option value="fixed_time">Fixed</option>
              <option value="sunrise_offset">Sunrise</option>
              <option value="sunset_offset">Sunset</option>
            </select>
            {#if es.type === 'fixed_time'}
              <input type="number" min={0} max={23} bind:value={es.hour} aria-label="Extra start hour" class="w-14 rounded border border-slate-700 bg-slate-900 px-1.5 py-1 text-center" />
              <span class="text-slate-500">:</span>
              <input type="number" min={0} max={59} bind:value={es.minute} aria-label="Extra start minute" class="w-14 rounded border border-slate-700 bg-slate-900 px-1.5 py-1 text-center" />
            {:else}
              <input type="number" min={-180} max={180} bind:value={es.offset_minutes} aria-label="Extra solar offset minutes" class="w-20 rounded border border-slate-700 bg-slate-900 px-1.5 py-1 text-center" />
              <span class="text-slate-500">min</span>
            {/if}
            <button
              type="button"
              onclick={() => removeExtraStart(idx)}
              class="ml-auto text-[11px] text-rose-400 hover:underline"
            >
              Remove
            </button>
          </div>
        {/each}
      </div>

      <!-- Intra-day Repeat -->
      <div class="space-y-1.5 pt-1">
        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={enableRepeat} />
          <span>Repeat Throughout Day (Germination / Syringe)</span>
          <HelpTip text="Automatically repeats this program N additional times on the same day separated by the chosen interval (e.g. 3 repeats every 180 min keeps newly seeded grass damp all day)." />
        </label>
        {#if enableRepeat}
          <div class="grid grid-cols-2 gap-2">
            <label>
              <span class="text-slate-400">Extra Repeats</span>
              <input type="number" min={1} max={12} bind:value={repeatCount} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1" />
            </label>
            <label>
              <span class="text-slate-400">Every (min)</span>
              <input type="number" min={15} max={720} step={15} bind:value={repeatIntervalMins} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1" />
            </label>
          </div>
        {/if}
      </div>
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

    <div class="flex gap-2">
      {#if editingId !== null}
        <button
          type="button"
          onclick={resetForm}
          class="rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-300 hover:bg-slate-700"
        >
          Cancel
        </button>
      {/if}
      <button
        type="submit"
        class="flex-1 rounded-lg py-2 text-sm font-semibold text-slate-950 {editingId !== null
          ? 'bg-sky-400 hover:bg-sky-300'
          : 'bg-emerald-500 hover:bg-emerald-400'}"
      >
        {editingId !== null ? 'Update Program' : 'Save Program'}
      </button>
    </div>
  </form>
</div>
