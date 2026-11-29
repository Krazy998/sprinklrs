<script lang="ts">
  import { apiFetch } from '../lib/api';
  import type { ApiTokenRecord, SystemSettings, UpdaterStatus, ZoneConfig } from '../lib/types';

  interface Props {
    zones: ZoneConfig[];
    settings: SystemSettings;
    tokens: ApiTokenRecord[];
    updater: UpdaterStatus | null;
    onRefresh: () => void;
  }

  let { zones, settings, tokens, updater, onRefresh }: Props = $props();

  let draftSettings = $derived<SystemSettings>(structuredClone($state.snapshot(settings)));
  let newTokenName = $state('');
  let createdPlaintext = $state<string | null>(null);
  let notice = $state<string | null>(null);

  async function saveZone(z: ZoneConfig) {
    await apiFetch(`/api/zones/${z.id}`, {
      method: 'PUT',
      body: JSON.stringify(z),
    });
    notice = `Saved Zone ${z.id}`;
    onRefresh();
  }

  async function saveSettings() {
    await apiFetch('/api/settings', {
      method: 'PUT',
      body: JSON.stringify(draftSettings),
    });
    notice = 'Saved controller settings';
    onRefresh();
  }

  async function createToken() {
    if (!newTokenName.trim()) return;
    const res = await apiFetch<{ record: ApiTokenRecord; plaintext_token: string }>(
      '/api/auth/tokens',
      {
        method: 'POST',
        body: JSON.stringify({ name: newTokenName }),
      }
    );
    createdPlaintext = res.plaintext_token;
    newTokenName = '';
    onRefresh();
  }

  async function deleteToken(id: number) {
    await apiFetch(`/api/auth/tokens/${id}`, { method: 'DELETE' });
    onRefresh();
  }

  async function updaterAction(path: string) {
    await apiFetch(path, { method: 'POST' });
    onRefresh();
  }
</script>

<div class="space-y-6">
  {#if notice}
    <div class="rounded-lg border border-emerald-500/40 bg-emerald-950/50 px-4 py-2 text-xs text-emerald-200">
      {notice}
    </div>
  {/if}

  <!-- Zones Table -->
  <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
    <h2 class="mb-3 text-base font-semibold">Zones & Hard Safety Fuses</h2>
    <div class="overflow-x-auto">
      <table class="w-full text-left text-xs">
        <thead class="border-b border-slate-800 text-slate-400">
          <tr>
            <th class="py-2">ID</th>
            <th class="py-2">Name</th>
            <th class="py-2">Role</th>
            <th class="py-2">Group</th>
            <th class="py-2">Max Fuse (s)</th>
            <th class="py-2">Enabled</th>
            <th class="py-2"></th>
          </tr>
        </thead>
        <tbody class="divide-y divide-slate-800/70">
          {#each zones as z (z.id)}
            <tr>
              <td class="py-2 font-mono">Z{z.id}</td>
              <td class="py-2 pr-2">
                <input
                  type="text"
                  bind:value={z.name}
                  class="w-36 rounded border border-slate-700 bg-slate-950 px-2 py-1"
                />
              </td>
              <td class="py-2 pr-2">
                <select
                  bind:value={z.role}
                  class="rounded border border-slate-700 bg-slate-950 px-2 py-1"
                >
                  <option value="standard">Standard</option>
                  <option value="master_valve">Master Valve</option>
                  <option value="pump_start">Pump Start</option>
                </select>
              </td>
              <td class="py-2 pr-2">
                <input
                  type="number"
                  min={0}
                  max={15}
                  bind:value={z.group_id}
                  class="w-14 rounded border border-slate-700 bg-slate-950 px-2 py-1"
                />
              </td>
              <td class="py-2 pr-2">
                <input
                  type="number"
                  min={60}
                  max={14400}
                  bind:value={z.max_runtime_secs}
                  class="w-20 rounded border border-slate-700 bg-slate-950 px-2 py-1"
                />
              </td>
              <td class="py-2">
                <input type="checkbox" bind:checked={z.enabled} />
              </td>
              <td class="py-2 text-right">
                <button
                  onclick={() => saveZone(z)}
                  class="rounded bg-emerald-500/20 px-2.5 py-1 text-emerald-300 hover:bg-emerald-500/30"
                >
                  Save
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>

  <!-- Weather, MQTT, & Sensors Settings -->
  <section class="grid gap-6 lg:grid-cols-2">
    <div class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <h2 class="text-base font-semibold">Open-Meteo Smart Weather</h2>
      <label class="flex items-center gap-2">
        <input type="checkbox" bind:checked={draftSettings.weather.enabled} /> Enable Weather Scaling
      </label>
      <div class="grid grid-cols-2 gap-3">
        <label>
          <span class="text-slate-400">Latitude</span>
          <input type="number" step="0.0001" bind:value={draftSettings.weather.latitude} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Longitude</span>
          <input type="number" step="0.0001" bind:value={draftSettings.weather.longitude} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Baseline ETo (mm/day)</span>
          <input type="number" step="0.1" bind:value={draftSettings.weather.baseline_eto_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Pre-Rain Skip (mm)</span>
          <input type="number" step="0.5" bind:value={draftSettings.weather.pre_rain_skip_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Freeze Guard (°C)</span>
          <input type="number" step="0.5" bind:value={draftSettings.weather.freeze_guard_c} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Wind Guard (km/h)</span>
          <input type="number" step="1" bind:value={draftSettings.weather.wind_guard_kph} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">UTC Offset (minutes)</span>
          <input type="number" step="30" bind:value={draftSettings.timezone_offset_mins} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
      </div>
    </div>

    <div class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <h2 class="text-base font-semibold">Home Assistant MQTT Auto-Discovery</h2>
      <label class="flex items-center gap-2">
        <input type="checkbox" bind:checked={draftSettings.mqtt.enabled} /> Enable MQTT Bridge
      </label>
      <div class="grid grid-cols-2 gap-3">
        <label>
          <span class="text-slate-400">Broker Host</span>
          <input type="text" bind:value={draftSettings.mqtt.host} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Port</span>
          <input type="number" bind:value={draftSettings.mqtt.port} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Discovery Prefix</span>
          <input type="text" bind:value={draftSettings.mqtt.discovery_prefix} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
        <label>
          <span class="text-slate-400">Base Topic</span>
          <input type="text" bind:value={draftSettings.mqtt.base_topic} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
        </label>
      </div>
      <div class="pt-2">
        <button
          onclick={saveSettings}
          class="rounded-lg bg-emerald-500 px-4 py-2 font-semibold text-slate-950 hover:bg-emerald-400"
        >
          Save Weather & MQTT Settings
        </button>
      </div>
    </div>
  </section>

  <!-- API Tokens & Signed Auto-Updater -->
  <section class="grid gap-6 lg:grid-cols-2">
    <div class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <h2 class="text-base font-semibold">Bearer API Tokens</h2>
      <div class="flex gap-2">
        <input
          type="text"
          placeholder="Token label (e.g. Home Assistant)"
          bind:value={newTokenName}
          class="flex-1 rounded border border-slate-700 bg-slate-950 px-3 py-1.5"
        />
        <button
          onclick={createToken}
          class="rounded-lg bg-sky-500 px-3 py-1.5 font-semibold text-slate-950 hover:bg-sky-400"
        >
          Generate
        </button>
      </div>

      {#if createdPlaintext}
        <div class="rounded-lg border border-amber-500/40 bg-amber-950/40 p-3">
          <p class="font-semibold text-amber-300">Copy this token now (shown only once):</p>
          <code class="mt-1 block break-all font-mono text-amber-100">{createdPlaintext}</code>
        </div>
      {/if}

      <div class="space-y-1.5">
        {#each tokens as t (t.id)}
          <div class="flex items-center justify-between rounded border border-slate-800 bg-slate-950 px-3 py-2">
            <div>
              <span class="font-medium text-slate-100">{t.name}</span>
              <span class="ml-2 font-mono text-slate-500">{t.prefix}…</span>
            </div>
            <button
              onclick={() => deleteToken(t.id)}
              class="text-rose-400 hover:text-rose-300"
            >
              Revoke
            </button>
          </div>
        {/each}
      </div>
    </div>

    <div class="space-y-3 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <h2 class="text-base font-semibold">Signed GitHub Auto-Updater</h2>
      {#if updater}
        <p class="text-slate-400">
          Repo: <span class="font-mono text-slate-200">{updater.repo}</span> · Current:
          <span class="font-mono text-emerald-300">v{updater.current_version}</span>
        </p>
        <p class="text-slate-400">
          Private Repo PAT: {updater.token_configured ? 'Configured' : 'Not set'} · State:
          <span class="font-semibold text-slate-100">{updater.state.state}</span>
        </p>
        {#if updater.state.state === 'failed'}
          <p class="text-rose-300">{updater.state.reason}</p>
        {/if}
        <div class="flex flex-wrap gap-2 pt-2">
          <button
            onclick={() => updaterAction('/api/updater/check')}
            class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 font-medium hover:bg-slate-700"
          >
            Check GitHub Releases
          </button>
          <button
            onclick={() => updaterAction('/api/updater/install')}
            disabled={updater.state.state !== 'available'}
            class="rounded-lg bg-emerald-500 px-3 py-1.5 font-semibold text-slate-950 hover:bg-emerald-400 disabled:opacity-40"
          >
            Verify & Install
          </button>
          <button
            onclick={() => updaterAction('/api/updater/rollback')}
            class="rounded-lg border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 font-medium text-amber-300 hover:bg-amber-500/25"
          >
            Rollback .prev
          </button>
        </div>
      {/if}
    </div>
  </section>
</div>
