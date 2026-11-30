<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { AnalyticsSummary, SystemSettings } from '../lib/types';

  interface Props {
    analytics: AnalyticsSummary | null;
    days: number;
    settings: SystemSettings | null;
    onChangeDays: (d: number) => void;
    onRefresh: () => void;
  }

  let { analytics, days, settings, onChangeDays, onRefresh }: Props = $props();

  let selectedZoneId = $state<string>('all');
  let editingTariff = $state(false);
  let draftCostPerKl = $state(0);
  let draftCurrency = $state('$');
  let tariffNotice = $state<string | null>(null);

  $effect(() => {
    draftCostPerKl = settings?.water_cost_per_kl ?? 0;
    draftCurrency = settings?.currency_symbol ?? '$';
  });

  async function saveTariff() {
    tariffNotice = null;
    await apiFetch('/api/settings/tariff', {
      method: 'PUT',
      body: JSON.stringify({
        water_cost_per_kl: Math.max(0, Number(draftCostPerKl) || 0),
        currency_symbol: draftCurrency.trim() || '$',
      }),
    });
    editingTariff = false;
    tariffNotice = 'Saved tariff';
    onRefresh();
  }

  let estimatedCost = $derived(
    ((analytics?.total_liters ?? 0) / 1000) * (settings?.water_cost_per_kl ?? 0)
  );

  let maxDailyMins = $derived(
    Math.max(1, ...(analytics?.daily.map((d) => d.total_duration_secs / 60) ?? [1]))
  );
  let maxZoneSecs = $derived(
    Math.max(1, ...(analytics?.by_zone.map((z) => z.total_duration_secs) ?? [1]))
  );
  let zoneFilterOptions = $derived.by(() => {
    const map = new Map<number, string>();
    for (const z of analytics?.by_zone ?? []) {
      map.set(z.zone_id, z.zone_name || `Zone ${z.zone_id}`);
    }
    for (const r of analytics?.recent_runs ?? []) {
      if (!map.has(r.zone_id)) {
        map.set(r.zone_id, r.zone_name || `Zone ${r.zone_id}`);
      }
    }
    return [...map.entries()]
      .sort((a, b) => a[0] - b[0])
      .map(([id, name]) => ({ id, name }));
  });
  let filteredRuns = $derived.by(() => {
    const runs = analytics?.recent_runs ?? [];
    if (selectedZoneId === 'all') return runs;
    const zid = Number(selectedZoneId);
    return runs.filter((r) => r.zone_id === zid);
  });

  function formatSourceBadge(source: string): { label: string; cls: string } {
    if (source === 'manual') {
      return { label: 'Manual', cls: 'bg-sky-500/20 text-sky-300' };
    }
    if (source.startsWith('manual:')) {
      return {
        label: `Manual · ${source.slice('manual:'.length)}`,
        cls: 'bg-indigo-500/20 text-indigo-300',
      };
    }
    if (source.startsWith('program:')) {
      return {
        label: source.slice('program:'.length),
        cls: 'bg-emerald-500/20 text-emerald-300',
      };
    }
    return { label: source, cls: 'bg-slate-800 text-slate-300' };
  }
</script>

<div class="space-y-6">
  <div class="flex items-center justify-between">
    <h2 class="text-lg font-semibold">Water & Runtime Analytics</h2>
    <div class="flex gap-1.5">
      {#each [7, 14, 30, 90] as d}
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
    <section class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase text-slate-400">Total Runtime ({analytics.days}d)</p>
        <p class="mt-1 text-2xl font-bold text-emerald-400">
          {formatDuration(analytics.total_duration_secs)}
        </p>
      </div>
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <p class="text-xs uppercase text-slate-400">Total Water Metered</p>
        <p class="mt-1 text-2xl font-bold text-sky-400">{analytics.total_liters.toFixed(1)} L</p>
        <p class="mt-1 text-[11px] text-slate-500">
          {(analytics.total_liters / 1000).toFixed(3)} kL
        </p>
      </div>
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
        <div class="flex items-center justify-between gap-2">
          <p class="text-xs uppercase text-slate-400">Est. Water Cost</p>
          <button
            onclick={() => (editingTariff = !editingTariff)}
            class="text-[11px] text-sky-400 hover:underline"
          >
            {editingTariff ? 'Cancel' : 'Set Rate'}
          </button>
        </div>
        {#if editingTariff}
          <div class="mt-2 flex items-center gap-1.5 text-xs">
            <input
              type="text"
              maxlength={4}
              bind:value={draftCurrency}
              aria-label="Currency symbol"
              class="w-10 rounded border border-slate-700 bg-slate-950 px-1.5 py-1 text-center"
            />
            <input
              type="number"
              min={0}
              step="0.05"
              bind:value={draftCostPerKl}
              aria-label="Water cost per kiloliter"
              class="w-20 rounded border border-slate-700 bg-slate-950 px-2 py-1"
            />
            <span class="text-slate-400">/kL</span>
            <button
              onclick={saveTariff}
              class="rounded bg-emerald-500 px-2 py-1 text-[11px] font-semibold text-slate-950 hover:bg-emerald-400"
            >
              Save
            </button>
          </div>
        {:else}
          <p class="mt-1 text-2xl font-bold text-amber-300">
            {(settings?.water_cost_per_kl ?? 0) > 0
              ? `${settings?.currency_symbol ?? '$'}${estimatedCost.toFixed(2)}`
              : '—'}
          </p>
          <p class="mt-1 text-[11px] text-slate-500">
            {(settings?.water_cost_per_kl ?? 0) > 0
              ? `${settings?.currency_symbol ?? '$'}${settings?.water_cost_per_kl.toFixed(2)} / kL`
              : tariffNotice ?? 'Click Set Rate to configure $/kL'}
          </p>
        {/if}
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

    <!-- Zone Run History Table -->
    <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
      <div class="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 class="text-sm font-semibold text-slate-200">Zone Run Time History</h3>
          <p class="text-xs text-slate-400">
            Showing {filteredRuns.length} recorded run{filteredRuns.length === 1 ? '' : 's'} in the last {analytics.days} days
          </p>
        </div>
        <div class="flex flex-wrap items-center gap-3 text-xs">
          <label class="flex items-center gap-2">
            <span class="text-slate-400">Zone:</span>
            <select
              bind:value={selectedZoneId}
              class="rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-100"
            >
              <option value="all">All Zones</option>
              {#each zoneFilterOptions as z}
                <option value={String(z.id)}>Z{z.id} · {z.name}</option>
              {/each}
            </select>
          </label>
          <a
            href={`/api/analytics/export.csv?days=${analytics.days}`}
            download={`sprinklrs-history-${analytics.days}d.csv`}
            class="rounded-md border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-sky-300 hover:bg-slate-700"
          >
            Export CSV
          </a>
        </div>
      </div>

      {#if filteredRuns.length === 0}
        <p class="py-6 text-center text-xs text-slate-500">
          No zone runs recorded for this selection yet.
        </p>
      {:else}
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="border-b border-slate-800 text-slate-400">
              <tr>
                <th class="py-2 pr-3">Started</th>
                <th class="py-2 pr-3">Zone</th>
                <th class="py-2 pr-3">Duration</th>
                <th class="py-2 pr-3">Water</th>
                <th class="py-2">Source</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70">
              {#each filteredRuns as r (r.id)}
                {@const src = formatSourceBadge(r.source)}
                <tr class="hover:bg-slate-800/30">
                  <td class="whitespace-nowrap py-2.5 pr-3 font-mono text-slate-300">
                    {new Date(r.started_at).toLocaleString()}
                  </td>
                  <td class="py-2.5 pr-3 font-medium text-slate-100">
                    <span class="font-mono text-emerald-300">Z{r.zone_id}</span> · {r.zone_name || `Zone ${r.zone_id}`}
                  </td>
                  <td class="whitespace-nowrap py-2.5 pr-3 font-mono font-semibold text-slate-100">
                    {formatDuration(r.duration_secs)}
                  </td>
                  <td class="whitespace-nowrap py-2.5 pr-3 font-mono text-sky-300">
                    {r.flow_liters > 0 ? `${r.flow_liters.toFixed(1)} L` : '—'}
                  </td>
                  <td class="py-2.5">
                    <span class="rounded-full px-2 py-0.5 text-[11px] font-medium {src.cls}">
                      {src.label}
                    </span>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  {/if}
</div>
