<script lang="ts">
  import { formatDuration } from '../lib/api';
  import type { AnalyticsSummary } from '../lib/types';

  interface Props {
    analytics: AnalyticsSummary | null;
    days: number;
    onChangeDays: (d: number) => void;
  }

  let { analytics, days, onChangeDays }: Props = $props();

  let maxDailyMins = $derived(
    Math.max(1, ...(analytics?.daily.map((d) => d.total_duration_secs / 60) ?? [1]))
  );
  let maxZoneSecs = $derived(
    Math.max(1, ...(analytics?.by_zone.map((z) => z.total_duration_secs) ?? [1]))
  );
</script>

<div class="space-y-6">
  <div class="flex items-center justify-between">
    <h2 class="text-lg font-semibold">Water & Runtime Analytics</h2>
    <div class="flex gap-1.5">
      {#each [7, 14, 30] as d}
        <button
          onclick={() => onChangeDays(d)}
          class="rounded-md px-2.5 py-1 text-xs font-medium {days === d
            ? 'bg-emerald-500 text-slate-950'
            : 'border border-slate-700 bg-slate-900 text-slate-300'}"
        >
          {d}d
        </button>
      {/each}
    </div>
  </div>

  {#if !analytics}
    <p class="text-sm text-slate-400">Loading analytics...</p>
  {:else}
    <section class="grid gap-3 sm:grid-cols-3">
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase text-slate-400">Total Runtime ({analytics.days}d)</p>
        <p class="mt-1 text-2xl font-bold text-emerald-400">
          {formatDuration(analytics.total_duration_secs)}
        </p>
      </div>
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase text-slate-400">Total Water Metered</p>
        <p class="mt-1 text-2xl font-bold text-sky-400">{analytics.total_liters.toFixed(1)} L</p>
      </div>
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase text-slate-400">Completed Zone Runs</p>
        <p class="mt-1 text-2xl font-bold text-slate-100">{analytics.total_runs}</p>
      </div>
    </section>

    <!-- Pure-SVG Daily Runtime Chart -->
    <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
      <h3 class="mb-4 text-sm font-semibold text-slate-200">Daily Irrigation Runtime (minutes)</h3>
      {#if analytics.daily.length === 0}
        <p class="py-6 text-center text-xs text-slate-500">No recorded runs in this period yet.</p>
      {:else}
        <svg viewBox="0 0 600 180" class="h-44 w-full">
          {#each analytics.daily as d, i}
            {@const mins = d.total_duration_secs / 60}
            {@const barW = Math.min(40, Math.floor(540 / analytics.daily.length) - 6)}
            {@const x = 30 + i * (540 / analytics.daily.length)}
            {@const h = Math.max(4, (mins / maxDailyMins) * 125)}
            <rect
              x={x}
              y={145 - h}
              width={barW}
              height={h}
              rx="4"
              class="fill-emerald-400/80"
            />
            <text x={x + barW / 2} y="165" text-anchor="middle" class="fill-slate-400 text-[9px]">
              {d.date.slice(5)}
            </text>
            <text x={x + barW / 2} y={140 - h} text-anchor="middle" class="fill-slate-300 text-[9px]">
              {mins.toFixed(0)}m
            </text>
          {/each}
        </svg>
      {/if}
    </section>

    <!-- Per-Zone Breakdown -->
    <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
      <h3 class="mb-3 text-sm font-semibold text-slate-200">Usage by Zone</h3>
      {#if analytics.by_zone.length === 0}
        <p class="text-xs text-slate-500">No zone usage recorded yet.</p>
      {:else}
        <div class="space-y-2.5">
          {#each analytics.by_zone as z}
            <div>
              <div class="flex justify-between text-xs">
                <span>Zone {z.zone_id} · {z.zone_name}</span>
                <span class="text-slate-400">
                  {formatDuration(z.total_duration_secs)} · {z.total_liters.toFixed(1)} L ({z.runs} runs)
                </span>
              </div>
              <div class="mt-1 h-2 overflow-hidden rounded-full bg-slate-800">
                <div
                  class="h-full bg-sky-400"
                  style="width: {Math.round((z.total_duration_secs / maxZoneSecs) * 100)}%"
                ></div>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}
</div>
