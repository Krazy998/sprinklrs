<script lang="ts">
  import { apiFetch, formatDuration } from '../lib/api';
  import type {
    ControllerSnapshot,
    EventLogEntry,
    SystemInfoResponse,
    UpdaterStatus,
  } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    snapshot: ControllerSnapshot | null;
    systemInfo: SystemInfoResponse | null;
    events: EventLogEntry[];
    updater: UpdaterStatus | null;
    onRefresh: () => void;
  }

  let { snapshot, systemInfo, events, updater, onRefresh }: Props = $props();
  let busy = $state(false);
  let busyAction = $state<'check' | 'install' | 'rollback' | null>(null);
  let notice = $state<string | null>(null);
  let showChangelog = $state(false);
  let eventCategory = $state<string>('all');

  let filteredEvents = $derived(
    eventCategory === 'all' ? events : events.filter((e) => e.category === eventCategory)
  );

  interface NoteToken {
    kind: 'text' | 'code' | 'bold';
    text: string;
  }

  interface NoteBlock {
    kind: 'heading' | 'bullet' | 'paragraph';
    tokens: NoteToken[];
  }

  function formatVersion(v: string | null | undefined): string {
    if (!v) return '';
    return v.startsWith('v') ? v : `v${v}`;
  }

  function formatReleaseDate(iso: string | null | undefined): string | null {
    if (!iso) return null;
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return null;
    return d.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  }

  function tokenizeInline(raw: string): NoteToken[] {
    // Strip markdown links [label](url) -> label before tokenizing inline code/bold safely.
    const text = raw.replace(/\[([^\]]+)\]\((https?:\/\/[^)]+)\)/g, '$1');
    const tokens: NoteToken[] = [];
    const pattern = /(`[^`]+`|\*\*[^*]+\*\*)/g;
    let last = 0;
    let match: RegExpExecArray | null;
    while ((match = pattern.exec(text)) !== null) {
      if (match.index > last) {
        tokens.push({ kind: 'text', text: text.slice(last, match.index) });
      }
      const chunk = match[0];
      if (chunk.startsWith('`') && chunk.endsWith('`')) {
        tokens.push({ kind: 'code', text: chunk.slice(1, -1) });
      } else if (chunk.startsWith('**') && chunk.endsWith('**')) {
        tokens.push({ kind: 'bold', text: chunk.slice(2, -2) });
      }
      last = match.index + chunk.length;
    }
    if (last < text.length) {
      tokens.push({ kind: 'text', text: text.slice(last) });
    }
    return tokens;
  }

  function parseReleaseNotes(md: string): NoteBlock[] {
    const blocks: NoteBlock[] = [];
    for (const rawLine of md.split(/\r?\n/)) {
      const line = rawLine.trim();
      if (!line || line === '---' || line === '***') continue;
      if (/^#{1,4}\s+/.test(line)) {
        blocks.push({
          kind: 'heading',
          tokens: tokenizeInline(line.replace(/^#{1,4}\s+/, '')),
        });
      } else if (/^[-*+]\s+/.test(line)) {
        blocks.push({
          kind: 'bullet',
          tokens: tokenizeInline(line.replace(/^[-*+]\s+/, '')),
        });
      } else {
        blocks.push({
          kind: 'paragraph',
          tokens: tokenizeInline(line),
        });
      }
    }
    return blocks;
  }

  let parsedNotes = $derived(
    updater?.latest_release?.notes ? parseReleaseNotes(updater.latest_release.notes) : []
  );

  function updaterBadge(state: UpdaterStatus['state']): { label: string; cls: string } {
    switch (state.state) {
      case 'available':
        return { label: 'Update Available', cls: 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/40' };
      case 'up_to_date':
        return { label: 'Up to Date', cls: 'bg-emerald-500/15 text-emerald-300' };
      case 'checking':
        return { label: 'Checking...', cls: 'bg-sky-500/15 text-sky-300' };
      case 'downloading':
        return { label: 'Downloading & Verifying...', cls: 'bg-sky-500/20 text-sky-300' };
      case 'deferred_valves_active':
        return { label: 'Waiting for Valves', cls: 'bg-amber-500/20 text-amber-300' };
      case 'ready_to_restart':
        return { label: 'Restarting...', cls: 'bg-amber-500/20 text-amber-200' };
      case 'failed':
        return { label: 'Check Failed', cls: 'bg-rose-500/20 text-rose-300' };
      default:
        return { label: 'Not Checked', cls: 'bg-slate-800 text-slate-400' };
    }
  }

  function levelBadge(level: string): string {
    if (level === 'error') return 'bg-rose-500/20 text-rose-300';
    if (level === 'warn') return 'bg-amber-500/20 text-amber-300';
    return 'bg-sky-500/15 text-sky-300';
  }

  async function checkForUpdates() {
    busy = true;
    busyAction = 'check';
    notice = null;
    try {
      const res = await apiFetch<UpdaterStatus>('/api/updater/check', { method: 'POST' });
      if (res.state.state === 'available') {
        notice = `Update ${formatVersion(res.state.latest)} is ready to install.`;
        showChangelog = true;
      } else if (res.state.state === 'up_to_date') {
        notice = `You're running the latest version (${formatVersion(res.current_version)}).`;
      } else if (res.state.state === 'failed') {
        notice = null;
      }
      onRefresh();
    } catch (e) {
      notice = e instanceof Error ? e.message : 'Update check failed';
    } finally {
      busy = false;
      busyAction = null;
    }
  }

  async function installUpdate() {
    const target = updater?.state.state === 'available' ? formatVersion(updater.state.latest) : 'latest version';
    busy = true;
    busyAction = 'install';
    notice = null;
    try {
      const res = await apiFetch<UpdaterStatus>('/api/updater/install', { method: 'POST' });
      if (res.state.state === 'deferred_valves_active') {
        notice = `${target} is verified and staged. It will apply automatically once active valves stop.`;
      } else if (res.state.state === 'ready_to_restart') {
        notice = `${target} verified and installed. Restarting controller...`;
      } else if (res.state.state === 'failed') {
        notice = null;
      }
      onRefresh();
    } catch (e) {
      notice = e instanceof Error ? e.message : 'Update install failed';
    } finally {
      busy = false;
      busyAction = null;
    }
  }

  async function rollbackUpdate() {
    const targetLabel = updater?.rollback_version
      ? formatVersion(updater.rollback_version)
      : 'the previous version';
    if (!confirm(`Roll back firmware to ${targetLabel} and restart the controller?`)) {
      return;
    }
    busy = true;
    busyAction = 'rollback';
    notice = null;
    try {
      await apiFetch<UpdaterStatus>('/api/updater/rollback', { method: 'POST' });
      notice = `Restored ${targetLabel}. Restarting controller...`;
      onRefresh();
    } catch (e) {
      notice = e instanceof Error ? e.message : 'Rollback failed';
    } finally {
      busy = false;
      busyAction = null;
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
                {@const isActive = snapshot ? snapshot.active_zones.includes(b.zone_id) : b.active}
                <div
                  class="rounded-md border px-2 py-1.5 text-center text-[11px] {isActive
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
        <div class="flex items-center justify-between">
          <h4 class="text-xs font-semibold uppercase tracking-wider text-slate-400">
            Configured GPIO Sensor Inputs
          </h4>
          {#if snapshot}
            <span class="text-[10px] font-medium text-emerald-400">Live via WebSocket</span>
          {/if}
        </div>
        <div class="grid gap-3 sm:grid-cols-3">
          {#each systemInfo.gpio.sensors as s}
            {@const liveText = !s.enabled
              ? 'Disabled'
              : snapshot && s.name === 'Pulse Flow Meter'
                ? `${snapshot.flow_rate_lpm.toFixed(2)} L/min (${snapshot.flow_total_pulses ?? 0} pulses)`
                : snapshot && s.name === 'Rain Sensor'
                  ? snapshot.rain_sensor_active
                    ? 'WET (active)'
                    : 'Dry'
                  : snapshot && s.name === 'Soil Moisture'
                    ? snapshot.soil_wet
                      ? 'WET (saturated)'
                      : 'Normal'
                    : s.live_value}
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
                {liveText}
              </p>
              <p class="mt-1 text-[11px] text-slate-500">{s.config}</p>
            </div>
          {/each}
        </div>
      </div>
    </section>

    <!-- Software Updates -->
    {#if updater}
      {@const badge = updaterBadge(updater.state)}
      {@const latestDate = formatReleaseDate(updater.latest_release?.published_at)}
      {@const rollbackLabel = updater.rollback_version
        ? formatVersion(updater.rollback_version)
        : 'Previous Version'}
      <section class="space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="text-sm font-semibold text-slate-100">Software Updates</h3>
            <span class="rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
              Ed25519 Signed
            </span>
            <HelpTip text="Downloads are verified with SHA-256 and an embedded Ed25519 public key before replacing the controller binary. Active watering finishes before any restart, and the previous version is kept for one-click rollback." />
          </div>
          <span class="rounded-full px-2.5 py-0.5 text-[11px] font-semibold {badge.cls}">
            {badge.label}
          </span>
        </div>

        <!-- Installed vs Latest Version Cards -->
        <div class="grid gap-3 sm:grid-cols-2">
          <div class="rounded-lg border border-slate-800 bg-slate-950/70 p-3.5">
            <div class="text-[11px] font-medium uppercase tracking-wider text-slate-400">
              Installed Version
            </div>
            <div class="mt-1 flex items-baseline gap-2">
              <span class="font-mono text-base font-bold text-slate-100">
                {formatVersion(updater.current_version)}
              </span>
              {#if updater.state.state === 'up_to_date'}
                <span class="text-[11px] text-emerald-400">Latest</span>
              {/if}
            </div>
            <p class="mt-1 text-[11px] text-slate-500">
              {#if updater.rollback_available}
                Rollback backup saved: <span class="font-mono text-slate-300">{rollbackLabel}</span>
              {:else}
                Currently running firmware
              {/if}
            </p>
          </div>

          <div
            class="rounded-lg border p-3.5 {updater.state.state === 'available'
              ? 'border-emerald-500/40 bg-emerald-500/5'
              : 'border-slate-800 bg-slate-950/70'}"
          >
            <div class="text-[11px] font-medium uppercase tracking-wider text-slate-400">
              Latest Available
            </div>
            <div class="mt-1 flex items-baseline gap-2">
              {#if updater.latest_version}
                <span
                  class="font-mono text-base font-bold {updater.state.state === 'available'
                    ? 'text-emerald-300'
                    : 'text-slate-200'}"
                >
                  {formatVersion(updater.latest_version)}
                </span>
                {#if updater.state.state === 'available'}
                  <span class="rounded bg-emerald-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300">
                    New
                  </span>
                {/if}
              {:else}
                <span class="font-mono text-base font-semibold text-slate-500">—</span>
              {/if}
            </div>
            <p class="mt-1 text-[11px] text-slate-500">
              {#if latestDate}
                Released {latestDate}
              {:else if updater.state.state === 'up_to_date'}
                You are on the latest release
              {:else}
                Click "Check for Updates" to check now
              {/if}
            </p>
          </div>
        </div>

        <!-- Contextual Notices & Errors -->
        {#if updater.state.state === 'failed'}
          <div class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-rose-200">
            <p class="font-medium text-rose-300">Could not complete update check</p>
            <p class="mt-0.5 text-[11px] text-rose-200/90">{updater.state.reason}</p>
            {#if !updater.token_configured}
              <p class="mt-1 text-[11px] text-slate-400">
                Tip: If you hit GitHub API rate limits on a shared IP (or run a private fork), you can optionally set <code class="font-mono text-slate-300">SPRINKLRS_GITHUB_TOKEN</code> in <code class="font-mono text-slate-300">/etc/sprinklrs/env</code>.
              </p>
            {/if}
          </div>
        {:else if updater.state.state === 'deferred_valves_active'}
          <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-amber-200">
            <span class="font-mono font-semibold">{formatVersion(updater.state.version)}</span> is verified and ready.
            Installation will complete automatically as soon as active valves close.
          </div>
        {:else if updater.state.state === 'ready_to_restart'}
          <div class="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-emerald-200">
            Controller is restarting into <span class="font-mono font-semibold">{formatVersion(updater.state.version)}</span>.
            The page will reconnect automatically in a few seconds.
          </div>
        {:else if notice}
          <div class="rounded-lg border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-sky-200">
            {notice}
          </div>
        {/if}

        <!-- Action Buttons -->
        <div class="flex flex-wrap items-center gap-2 pt-0.5">
          <button
            disabled={busy}
            onclick={checkForUpdates}
            class="rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 font-medium text-slate-100 hover:bg-slate-700 disabled:opacity-40"
          >
            {busyAction === 'check' ? 'Checking...' : 'Check for Updates'}
          </button>

          <button
            disabled={busy || updater.state.state !== 'available'}
            onclick={installUpdate}
            class="rounded-lg bg-emerald-500 px-3.5 py-2 font-semibold text-slate-950 hover:bg-emerald-400 disabled:opacity-40"
          >
            {#if busyAction === 'install'}
              Verifying & Installing...
            {:else if updater.state.state === 'available'}
              Verify & Install {formatVersion(updater.state.latest)}
            {:else}
              Verify & Install
            {/if}
          </button>

          {#if updater.latest_release}
            <button
              type="button"
              onclick={() => (showChangelog = !showChangelog)}
              class="rounded-lg border border-sky-500/40 bg-sky-500/10 px-3.5 py-2 font-medium text-sky-300 hover:bg-sky-500/20"
            >
              {showChangelog
                ? 'Hide Changelog'
                : `What's New (${formatVersion(updater.latest_release.version)})`}
            </button>
          {/if}

          <button
            disabled={busy || !updater.rollback_available}
            onclick={rollbackUpdate}
            title={updater.rollback_available
              ? `Restore ${rollbackLabel} and restart the controller`
              : 'A rollback backup is saved automatically the first time you install an update'}
            class="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3.5 py-2 font-medium text-amber-300 hover:bg-amber-500/25 disabled:cursor-not-allowed disabled:border-slate-800 disabled:bg-slate-900 disabled:text-slate-500"
          >
            {#if busyAction === 'rollback'}
              Rolling Back...
            {:else if updater.rollback_available}
              Rollback to {rollbackLabel}
            {:else}
              Rollback Unavailable
            {/if}
          </button>
        </div>

        <!-- Collapsible Release Notes / Changelog Drawer -->
        {#if showChangelog && updater.latest_release}
          <div class="rounded-lg border border-slate-800 bg-slate-950/80 p-4">
            <div class="mb-3 flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 pb-2.5">
              <div>
                <h4 class="text-xs font-semibold text-slate-100">
                  {updater.latest_release.title || `Release ${formatVersion(updater.latest_release.version)}`}
                </h4>
                {#if latestDate}
                  <p class="text-[11px] text-slate-400">Published {latestDate}</p>
                {/if}
              </div>
              {#if updater.latest_release.html_url}
                <a
                  href={updater.latest_release.html_url}
                  target="_blank"
                  rel="noopener noreferrer"
                  class="text-[11px] font-medium text-sky-400 hover:text-sky-300 hover:underline"
                >
                  View full release ↗
                </a>
              {/if}
            </div>

            {#if parsedNotes.length === 0}
              <p class="text-slate-400">No release notes were published for this version.</p>
            {:else}
              <div class="max-h-72 space-y-2 overflow-y-auto pr-1 text-xs leading-relaxed">
                {#each parsedNotes as block}
                  {#if block.kind === 'heading'}
                    <h5 class="pt-1.5 text-[11px] font-semibold uppercase tracking-wider text-emerald-400 first:pt-0">
                      {#each block.tokens as t}{t.text}{/each}
                    </h5>
                  {:else if block.kind === 'bullet'}
                    <div class="flex items-start gap-2 pl-1 text-slate-200">
                      <span class="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-400/80"></span>
                      <p>
                        {#each block.tokens as t}
                          {#if t.kind === 'code'}
                            <code class="rounded bg-slate-800 px-1 py-0.5 font-mono text-[11px] text-sky-300">{t.text}</code>
                          {:else if t.kind === 'bold'}
                            <strong class="font-semibold text-slate-100">{t.text}</strong>
                          {:else}
                            {t.text}
                          {/if}
                        {/each}
                      </p>
                    </div>
                  {:else}
                    <p class="text-slate-300">
                      {#each block.tokens as t}
                        {#if t.kind === 'code'}
                          <code class="rounded bg-slate-800 px-1 py-0.5 font-mono text-[11px] text-sky-300">{t.text}</code>
                        {:else if t.kind === 'bold'}
                          <strong class="font-semibold text-slate-100">{t.text}</strong>
                        {:else}
                          {t.text}
                        {/if}
                      {/each}
                    </p>
                  {/if}
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <p class="text-[11px] text-slate-500">
          Automatic update checks run every 6 hours. Every release is cryptographically verified before swapping.
        </p>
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
