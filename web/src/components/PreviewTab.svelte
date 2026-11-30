<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { DayPreview } from '../lib/types';

  interface Props {
    preview: DayPreview[];
    onRefresh: () => void;
  }

  let { preview, onRefresh }: Props = $props();
  let refreshing = $state(false);

  async function refreshWeather() {
    refreshing = true;
    try {
      await apiFetch('/api/weather/refresh', { method: 'POST' });
      onRefresh();
    } finally {
      refreshing = false;
    }
  }
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="text-lg font-semibold">7-Day Weather-Adjusted Schedule Preview</h2>
      <p class="text-xs text-slate-400">Powered by free Open-Meteo FAO-56 ETo & precipitation forecasts</p>
    </div>
    <button
      onclick={refreshWeather}
      disabled={refreshing}
      class="rounded-lg border border-sky-500/40 bg-sky-500/15 px-3 py-1.5 text-xs font-semibold text-sky-300 hover:bg-sky-500/25 disabled:opacity-50"
    >
      {refreshing ? 'Fetching Open-Meteo...' : 'Refresh Forecast'}
    </button>
  </div>

  <div class="grid gap-3 md:grid-cols-7">
    {#each preview as day (day.date)}
      {@const skippedAll = day.weather_decision.type !== 'run_scaled'}
      <div
        class="flex flex-col rounded-xl border p-3 {skippedAll
          ? 'border-sky-500/30 bg-sky-950/20'
          : 'border-slate-800 bg-slate-900/70'}"
      >
        <div class="flex items-baseline justify-between">
          <span class="text-sm font-bold text-slate-100">{day.weekday}</span>
          <span class="text-[11px] text-slate-400">{day.date.slice(5)}</span>
        </div>

        <div class="mt-2 space-y-1 text-[11px] text-slate-400">
          {#if day.temp_max_c !== null && day.temp_min_c !== null}
            <p>{Math.round(day.temp_min_c)}° / {Math.round(day.temp_max_c)}°C</p>
          {/if}
          {#if day.rain_mm !== null}
            <p class={day.rain_mm >= 5 ? 'text-sky-300 font-medium' : ''}>
              Rain: {day.rain_mm.toFixed(1)} mm
            </p>
          {/if}
          {#if day.past_rain_48h_mm !== null && day.past_rain_48h_mm > 0}
            <p class={day.weather_decision.type === 'skip_recent_rain' ? 'font-medium text-amber-300' : 'text-slate-500'}>
              Prev 48h: {day.past_rain_48h_mm.toFixed(1)} mm
            </p>
          {/if}
          {#if day.eto_mm !== null}
            <p>ETo: {day.eto_mm.toFixed(1)} mm</p>
          {/if}
        </div>

        <div class="mt-2">
          {#if day.weather_decision.type === 'run_scaled'}
            <span class="inline-block rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-300">
              Scale {day.scale_pct}%
            </span>
          {:else if day.weather_decision.type === 'skip_recent_rain'}
            <span class="inline-block rounded-full bg-amber-500/20 px-2 py-0.5 text-[10px] font-semibold text-amber-300">
              Skip: Prev Rain ({(day.weather_decision.past_rain_mm_tenths / 10).toFixed(1)}mm)
            </span>
          {:else}
            <span class="inline-block rounded-full bg-amber-500/20 px-2 py-0.5 text-[10px] font-semibold text-amber-300">
              {day.weather_decision.type.replaceAll('_', ' ')}
            </span>
          {/if}
        </div>

        <div class="mt-3 flex-1 space-y-2 border-t border-slate-800/80 pt-2">
          {#if day.runs.length === 0}
            <p class="text-[11px] text-slate-500">No scheduled runs</p>
          {:else}
            {#each day.runs as r}
              <div
                class="rounded-lg p-2 text-[11px] {r.skipped
                  ? 'border border-amber-500/25 bg-slate-950/60 text-slate-400'
                  : 'border border-emerald-500/30 bg-emerald-950/30 text-emerald-100'}"
              >
                <div class="flex justify-between font-medium {r.skipped ? 'line-through opacity-70' : ''}">
                  <span>{r.start_time_local}</span>
                  <span>{formatDuration(r.skipped ? r.total_duration_secs : r.scaled_duration_secs)}</span>
                </div>
                <p class="truncate text-[10px] {r.skipped ? 'line-through opacity-70' : 'opacity-80'}">
                  {r.program_name}
                </p>
                <p class="text-[10px] opacity-60">Z{r.zones.join(', Z')}</p>
                {#if r.skipped && r.skip_reason}
                  <p class="mt-1 text-[10px] font-medium leading-tight text-amber-300">
                    {r.skip_reason}
                  </p>
                {/if}
              </div>
            {/each}
          {/if}
        </div>
      </div>
    {/each}
  </div>
</div>
