<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type { EventLogEntry, SystemInfoResponse, UpdaterStatus } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    systemInfo: SystemInfoResponse | null;
    events: EventLogEntry[];
    updater: UpdaterStatus | null;
    onRefresh: () => void;
  }

  let { systemInfo, events, updater, onRefresh }: Props = $props();
  let busy = $state(false);
  let notice = $state<string | null>(null);
  let eventCategory = $state<string>('all');

  let filteredEvents = $derived(
    eventCategory === 'all' ? events : events.filter((e) => e.category === eventCategory)
  );

  function levelBadge(level: string): string {
    if (level === 'error') return 'bg-rose-500/20 text-rose-300';
    if (level === 'warn') return 'bg-amber-500/20 text-amber-300';
    return 'bg-sky-500/15 text-sky-300';
  }

  async function updaterAction(path: string, label: string) {
    busy = true;
    notice = null;
    try {
      await apiFetch(path, { method: 'POST' });
      notice = label;
      onRefresh();
    } catch (e) {
      notice = e instanceof Error ? e.message : 'Updater request failed';
    } finally {
      busy = false;
    }
  }
</script>

{#if !systemInfo}
  <p class="text-sm text-slate-400">Loading system & GPIO diagnostics...</p>
{:else}
  <div class="space-y-6">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold">System & Hardware Diagnostics</h2>
        <p class="text-xs text-slate-400">Live Raspberry Pi / host telemetry, controller clock, and OSPi 74HC595 GPIO register state</p>
      </div>
      <button
        onclick={onRefresh}
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium hover:bg-slate-700"
      >
        Refresh Diagnostics
      </button>
    </div>

    <!-- Date/Time & Key System Information -->
    <section class="grid gap-4 lg:grid-cols-2">
      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="mb-3 text-sm font-semibold text-emerald-400">Date & Time</h3>
        <dl class="grid grid-cols-2 gap-y-2.5 text-xs">
          <dt class="text-slate-400">Controller Local Time</dt>
          <dd class="font-mono font-semibold text-slate-100">{systemInfo.datetime.local_formatted}</dd>

          <dt class="text-slate-400">Timezone</dt>
          <dd class="font-mono text-slate-200">{systemInfo.datetime.timezone_label}</dd>

          <dt class="text-slate-400">UTC Clock</dt>
          <dd class="font-mono text-slate-300">{systemInfo.datetime.utc_iso}</dd>

          <dt class="text-slate-400">Controller Uptime</dt>
          <dd class="font-mono text-slate-200">{formatDuration(systemInfo.datetime.process_uptime_secs)}</dd>

          <dt class="text-slate-400">Host OS Uptime</dt>
          <dd class="font-mono text-slate-200">
            {systemInfo.datetime.host_uptime_secs !== null
              ? formatDuration(systemInfo.datetime.host_uptime_secs)
              : 'N/A'}
          </dd>

          <dt class="text-slate-400">Last Weather Sync</dt>
          <dd class="font-mono text-slate-300">
            {systemInfo.weather_last_fetched
              ? new Date(systemInfo.weather_last_fetched).toLocaleString()
              : 'Not fetched yet'}
          </dd>
        </dl>
      </div>

      <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="mb-3 text-sm font-semibold text-sky-400">Key System Information</h3>
        <dl class="grid grid-cols-2 gap-y-2.5 text-xs">
          <dt class="text-slate-400">Firmware Version</dt>
          <dd class="font-mono font-semibold text-emerald-300">v{systemInfo.version}</dd>

          <dt class="text-slate-400">Hostname</dt>
          <dd class="font-mono text-slate-200">{systemInfo.hostname}</dd>

          <dt class="text-slate-400">Hardware / CPU</dt>
          <dd class="truncate text-slate-200" title={systemInfo.device_model ?? ''}>
            {systemInfo.device_model ?? `${systemInfo.os} (${systemInfo.arch})`}
          </dd>

          <dt class="text-slate-400">OS / Architecture</dt>
          <dd class="text-slate-300">
            {systemInfo.distro ?? systemInfo.os} · <span class="font-mono">{systemInfo.arch}</span>
          </dd>

          <dt class="text-slate-400">CPU Temp / Load Avg</dt>
          <dd class="font-mono text-slate-200">
            {systemInfo.cpu_temp_c !== null ? `${systemInfo.cpu_temp_c.toFixed(1)}°C` : 'N/A'} ·
            {systemInfo.load_avg ? systemInfo.load_avg.map((v) => v.toFixed(2)).join(' / ') : 'N/A'}
          </dd>

          <dt class="text-slate-400">RAM (Host / Process)</dt>
          <dd class="font-mono text-slate-200">
            {systemInfo.memory_used_mb !== null && systemInfo.memory_total_mb !== null
              ? `${systemInfo.memory_used_mb} / ${systemInfo.memory_total_mb} MB`
              : 'N/A'}
            {systemInfo.process_rss_mb !== null ? ` (RSS ${systemInfo.process_rss_mb.toFixed(1)} MB)` : ''}
          </dd>

          <dt class="text-slate-400">SQLite WAL Database</dt>
          <dd class="truncate font-mono text-slate-300" title={systemInfo.db_path}>
            {systemInfo.db_size_kb !== null ? `${systemInfo.db_size_kb} KB` : 'N/A'} · {systemInfo.db_path}
          </dd>

          <dt class="text-slate-400">Web Server Protocol</dt>
          <dd>
            <span
              class="rounded-full px-2 py-0.5 text-[11px] font-medium {systemInfo.tls_active
                ? 'bg-emerald-500/20 text-emerald-300'
                : 'bg-slate-800 text-slate-300'}"
            >
              {systemInfo.tls_active ? 'HTTPS (TLS)' : 'HTTP'}
            </span>
          </dd>

          <dt class="text-slate-400">Home Assistant MQTT</dt>
          <dd>
            <span
              class="rounded-full px-2 py-0.5 text-[11px] font-medium {systemInfo.mqtt_connected
                ? 'bg-emerald-500/20 text-emerald-300'
                : 'bg-slate-800 text-slate-400'}"
            >
              {systemInfo.mqtt_connected ? 'Connected' : systemInfo.mqtt_enabled ? 'Disconnected' : 'Disabled'}
            </span>
          </dd>
        </dl>
      </div>
    </section>

    <!-- Detailed GPIO & OSPi 74HC595 Inspector -->
    <section class="space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="text-sm font-semibold text-amber-300">OSPi 74HC595 Shift-Register & GPIO State</h3>
          <p class="text-xs text-slate-400">
            Mode: <span class="font-semibold text-slate-200">{systemInfo.gpio.driver_mode}</span> ·
            {systemInfo.gpio.num_boards} board(s) ({systemInfo.gpio.total_zones} zones) ·
            Solenoid rising-edge stagger: {systemInfo.gpio.solenoid_stagger_ms}ms
            <HelpTip text="Spaces consecutive solenoid turn-on transitions by this delay so 24VAC inrush spikes never brown out the Raspberry Pi or power supply. Turning valves OFF always happens immediately." />
          </p>
        </div>
      </div>

      <!-- 74HC595 Control Pins Table -->
      <div class="overflow-x-auto">
        <table class="w-full text-left text-xs">
          <thead class="border-b border-slate-800 text-slate-400">
            <tr>
              <th class="py-2">Signal</th>
              <th class="py-2">BCM GPIO</th>
              <th class="py-2">Header Pin</th>
              <th class="py-2">Polarity</th>
              <th class="py-2">State</th>
              <th class="py-2">Description</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-slate-800/70">
            {#each systemInfo.gpio.shift_register_pins as p}
              <tr>
                <td class="py-2 font-mono font-semibold text-slate-100">{p.signal}</td>
                <td class="py-2 font-mono text-emerald-300">GPIO {p.bcm_gpio}</td>
                <td class="py-2 font-mono text-slate-300">
                  {p.physical_pin ? `Pin ${p.physical_pin}` : '—'}
                </td>
                <td class="py-2 text-slate-300">{p.active_low ? 'Active-LOW' : 'Active-HIGH'}</td>
                <td class="py-2">
                  <span class="rounded bg-slate-800 px-2 py-0.5 font-mono text-[11px] text-sky-300">
                    {p.state}
                  </span>
                </td>
                <td class="py-2 text-slate-400">{p.notes}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <!-- Shift Register Bitmasks per Board -->
      <div class="space-y-3 pt-2">
        <h4 class="text-xs font-semibold uppercase tracking-wider text-slate-400">
          Live Shift-Register Output Bits
        </h4>
        {#each systemInfo.gpio.boards as board}
          <div class="rounded-lg border border-slate-800 bg-slate-950/70 p-3">
            <div class="mb-2 flex items-center justify-between text-xs">
              <span class="font-semibold text-slate-200">
                Board {board.board_index} {board.board_index === 0 ? '(Main OSPi)' : '(Expansion)'}
              </span>
              <span class="font-mono text-slate-400">{board.binary} · {board.hex}</span>
            </div>
            <div class="grid grid-cols-4 gap-2 sm:grid-cols-8">
              {#each board.bits as b}
                <div
                  class="rounded-md border px-2 py-1.5 text-center text-[11px] {b.active
                    ? 'border-emerald-500/60 bg-emerald-500/20 text-emerald-200'
                    : 'border-slate-800 bg-slate-900 text-slate-400'}"
                >
                  <div class="font-mono font-bold">Q{b.bit} · Z{b.zone_id}</div>
                  <div class="truncate text-[10px] opacity-80">{b.zone_name}</div>
                </div>
              {/each}
            </div>
          </div>
        {/each}
      </div>

      <!-- GPIO Sensor Pins -->
      <div class="space-y-2 pt-2">
        <h4 class="text-xs font-semibold uppercase tracking-wider text-slate-400">
          Configured GPIO Sensor Inputs
        </h4>
        <div class="grid gap-3 sm:grid-cols-3">
          {#each systemInfo.gpio.sensors as s}
            <div class="rounded-lg border border-slate-800 bg-slate-950/70 p-3 text-xs">
              <div class="flex items-center justify-between">
                <span class="font-semibold text-slate-100">{s.name}</span>
                <span
                  class="rounded-full px-2 py-0.5 text-[10px] font-medium {s.enabled
                    ? 'bg-emerald-500/20 text-emerald-300'
                    : 'bg-slate-800 text-slate-400'}"
                >
                  {s.enabled ? `GPIO ${s.bcm_gpio}` : 'Disabled'}
                </span>
              </div>
              <p class="mt-1 font-mono {s.enabled ? 'text-sky-300' : 'text-slate-500'}">
                {s.enabled ? s.live_value : 'Disabled'}
              </p>
              <p class="mt-1 text-[11px] text-slate-500">{s.config}</p>
            </div>
          {/each}
        </div>
      </div>
    </section>

    <!-- Signed GitHub Auto-Updater -->
    {#if updater}
      <section class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="text-sm font-semibold">Signed GitHub Auto-Updater</h3>
          {#if notice}
            <span class="rounded bg-sky-500/15 px-2 py-0.5 text-[11px] text-sky-300">{notice}</span>
          {/if}
        </div>
        <p class="text-slate-400">
          Repository: <span class="font-mono text-slate-200">{updater.repo}</span> · Current:
          <span class="font-mono text-emerald-300">v{updater.current_version}</span> · Private Repo PAT:
          <span class="text-slate-200">{updater.token_configured ? 'Configured' : 'Not set'}</span> · State:
          <span class="font-semibold text-slate-100">{updater.state.state}</span>
        </p>
        {#if updater.state.state === 'failed'}
          <p class="text-rose-300">{updater.state.reason}</p>
        {/if}
        <div class="flex flex-wrap gap-2 pt-1">
          <button
            disabled={busy}
            onclick={() => updaterAction('/api/updater/check', 'Checked GitHub Releases')}
            class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 font-medium hover:bg-slate-700 disabled:opacity-40"
          >
            Check GitHub Releases
          </button>
          <button
            disabled={busy || updater.state.state !== 'available'}
            onclick={() => updaterAction('/api/updater/install', 'Started verified update install')}
            class="rounded-lg bg-emerald-500 px-3 py-1.5 font-semibold text-slate-950 hover:bg-emerald-400 disabled:opacity-40"
          >
            Verify & Install
          </button>
          <button
            disabled={busy}
            onclick={() => updaterAction('/api/updater/rollback', 'Rolled back to .prev binary')}
            class="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 font-medium text-amber-300 hover:bg-amber-500/25 disabled:opacity-40"
          >
            Rollback .prev
          </button>
        </div>
      </section>
    {/if}

    <!-- Live Controller Activity Log -->
    <section class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="text-sm font-semibold text-slate-100">Controller Activity & Event Log</h3>
          <p class="text-xs text-slate-400">
            Recent schedule triggers, weather/blackout skips, safety trips, and system changes ({filteredEvents.length} entries)
          </p>
        </div>
        <div class="flex items-center gap-2">
          <select
            bind:value={eventCategory}
            class="rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1 text-xs text-slate-200"
          >
            <option value="all">All Categories</option>
            <option value="schedule">Schedule</option>
            <option value="weather">Weather</option>
            <option value="safety">Safety</option>
            <option value="manual">Manual</option>
            <option value="settings">Settings</option>
            <option value="system">System</option>
          </select>
          <button
            onclick={onRefresh}
            class="rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs text-slate-200 hover:bg-slate-700"
          >
            Refresh
          </button>
        </div>
      </div>

      {#if filteredEvents.length === 0}
        <p class="py-4 text-center text-slate-500">No events recorded yet.</p>
      {:else}
        <div class="max-h-72 overflow-y-auto rounded-lg border border-slate-800 bg-slate-950/70">
          <table class="w-full text-left text-xs">
            <thead class="sticky top-0 border-b border-slate-800 bg-slate-950 text-slate-400">
              <tr>
                <th class="px-3 py-2">Time</th>
                <th class="px-2 py-2">Level</th>
                <th class="px-2 py-2">Category</th>
                <th class="px-3 py-2">Message</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/60">
              {#each filteredEvents as ev (ev.id)}
                <tr class="hover:bg-slate-900/60">
                  <td class="whitespace-nowrap px-3 py-2 font-mono text-[11px] text-slate-400">
                    {new Date(ev.timestamp).toLocaleString()}
                  </td>
                  <td class="px-2 py-2">
                    <span class="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase {levelBadge(ev.level)}">
                      {ev.level}
                    </span>
                  </td>
                  <td class="whitespace-nowrap px-2 py-2 font-mono text-[11px] text-slate-300">
                    {ev.category}
                  </td>
                  <td class="px-3 py-2 text-slate-200">{ev.message}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  </div>
{/if}
