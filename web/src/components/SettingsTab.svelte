<script lang="ts">
  import { apiFetch } from '../lib/api';
  import type { MqttSettings, SystemInfoResponse, SystemSettings, ZoneConfig } from '../lib/types';

  interface Props {
    zones: ZoneConfig[];
    settings: SystemSettings;
    systemInfo: SystemInfoResponse | null;
    onRefresh: () => void;
  }

  let { zones, settings, systemInfo, onRefresh }: Props = $props();

  let draftZones = $derived<ZoneConfig[]>(structuredClone($state.snapshot(zones)));
  let draftWeather = $derived(structuredClone($state.snapshot(settings.weather)));
  let draftUseSystemTz = $derived(settings.use_system_timezone);
  let draftTimezoneOffset = $derived(settings.timezone_offset_mins);
  let draftMqtt = $derived<MqttSettings>(structuredClone($state.snapshot(settings.mqtt)));

  let showMqttPassword = $state(false);
  let zonesNotice = $state<string | null>(null);
  let weatherNotice = $state<string | null>(null);
  let mqttNotice = $state<string | null>(null);
  let errorNotice = $state<string | null>(null);

  async function saveAllZones() {
    errorNotice = null;
    zonesNotice = null;
    try {
      await apiFetch('/api/zones', {
        method: 'PUT',
        body: JSON.stringify(draftZones),
      });
      zonesNotice = `Saved all ${draftZones.length} zones`;
      onRefresh();
    } catch (e) {
      errorNotice = e instanceof Error ? e.message : 'Failed to save zones';
    }
  }

  async function saveWeatherSettings() {
    errorNotice = null;
    weatherNotice = null;
    try {
      await apiFetch('/api/settings/weather', {
        method: 'PUT',
        body: JSON.stringify({
          use_system_timezone: draftUseSystemTz,
          timezone_offset_mins: draftTimezoneOffset,
          weather: draftWeather,
        }),
      });
      weatherNotice = 'Saved weather & timezone settings';
      onRefresh();
    } catch (e) {
      errorNotice = e instanceof Error ? e.message : 'Failed to save weather settings';
    }
  }

  function onToggleTls(checked: boolean) {
    draftMqtt.use_tls = checked;
    if (checked && draftMqtt.port === 1883) {
      draftMqtt.port = 8883;
    } else if (!checked && draftMqtt.port === 8883) {
      draftMqtt.port = 1883;
    }
  }

  async function saveMqttSettings() {
    errorNotice = null;
    mqttNotice = null;
    try {
      const payload: MqttSettings = {
        ...draftMqtt,
        username: draftMqtt.username?.trim() ? draftMqtt.username.trim() : null,
        password: draftMqtt.password ? draftMqtt.password : null,
        tls_ca_pem: draftMqtt.tls_ca_pem?.trim() ? draftMqtt.tls_ca_pem.trim() : null,
      };
      await apiFetch('/api/settings/mqtt', {
        method: 'PUT',
        body: JSON.stringify(payload),
      });
      mqttNotice = 'Saved Home Assistant MQTT settings (reconnecting broker if enabled)';
      onRefresh();
    } catch (e) {
      errorNotice = e instanceof Error ? e.message : 'Failed to save MQTT settings';
    }
  }
</script>

<div class="space-y-6">
  {#if errorNotice}
    <div class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-2.5 text-xs text-rose-200">
      {errorNotice}
    </div>
  {/if}

  <!-- Zones Table (Single Save All Button) -->
  <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
    <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-base font-semibold">Zones & Hard Safety Fuses</h2>
        <p class="text-xs text-slate-400">Edit multiple zones below and save all changes at once</p>
      </div>
      {#if zonesNotice}
        <span class="rounded-md bg-emerald-500/15 px-2.5 py-1 text-xs text-emerald-300">
          {zonesNotice}
        </span>
      {/if}
    </div>

    <div class="overflow-x-auto">
      <table class="w-full text-left text-xs">
        <thead class="border-b border-slate-800 text-slate-400">
          <tr>
            <th class="py-2">ID</th>
            <th class="py-2">Name</th>
            <th class="py-2">Role</th>
            <th class="py-2">Group</th>
            <th class="py-2">Max Fuse (s)</th>
            <th class="py-2">Master On/Off (s)</th>
            <th class="py-2">Enabled</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-slate-800/70">
          {#each draftZones as z (z.id)}
            <tr>
              <td class="py-2 font-mono text-slate-300">Z{z.id}</td>
              <td class="py-2 pr-2">
                <input
                  type="text"
                  bind:value={z.name}
                  class="w-40 rounded border border-slate-700 bg-slate-950 px-2 py-1"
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
                  class="w-16 rounded border border-slate-700 bg-slate-950 px-2 py-1"
                />
              </td>
              <td class="py-2 pr-2">
                <input
                  type="number"
                  min={60}
                  max={14400}
                  bind:value={z.max_runtime_secs}
                  class="w-24 rounded border border-slate-700 bg-slate-950 px-2 py-1"
                />
              </td>
              <td class="py-2 pr-2">
                <div class="flex items-center gap-1">
                  <input
                    type="number"
                    min={-120}
                    max={120}
                    bind:value={z.master_on_offset_secs}
                    title="Master valve on offset (seconds)"
                    class="w-16 rounded border border-slate-700 bg-slate-950 px-1.5 py-1"
                  />
                  <span class="text-slate-500">/</span>
                  <input
                    type="number"
                    min={-120}
                    max={120}
                    bind:value={z.master_off_offset_secs}
                    title="Master valve off offset (seconds)"
                    class="w-16 rounded border border-slate-700 bg-slate-950 px-1.5 py-1"
                  />
                </div>
              </td>
              <td class="py-2">
                <input type="checkbox" bind:checked={z.enabled} />
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="mt-4 flex justify-end border-t border-slate-800/80 pt-4">
      <button
        onclick={saveAllZones}
        class="rounded-lg bg-emerald-500 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-emerald-400"
      >
        Save All Zones
      </button>
    </div>
  </section>

  <!-- Separate Weather & Home Assistant MQTT Settings Cards -->
  <section class="grid gap-6 lg:grid-cols-2">
    <!-- Weather Settings -->
    <div class="flex flex-col justify-between space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <div class="space-y-3">
        <div class="flex items-center justify-between">
          <h2 class="text-base font-semibold">Open-Meteo Smart Weather</h2>
          {#if weatherNotice}
            <span class="rounded bg-emerald-500/15 px-2 py-0.5 text-[11px] text-emerald-300">
              {weatherNotice}
            </span>
          {/if}
        </div>
        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={draftWeather.enabled} /> Enable Predictive ETo Scaling & Guards
        </label>
        <div class="grid grid-cols-2 gap-3">
          <label>
            <span class="text-slate-400">Latitude</span>
            <input type="number" step="0.0001" bind:value={draftWeather.latitude} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Longitude</span>
            <input type="number" step="0.0001" bind:value={draftWeather.longitude} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Baseline ETo (mm/day)</span>
            <input type="number" step="0.1" bind:value={draftWeather.baseline_eto_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Pre-Rain Skip (mm)</span>
            <input type="number" step="0.5" bind:value={draftWeather.pre_rain_skip_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Freeze Guard (°C)</span>
            <input type="number" step="0.5" bind:value={draftWeather.freeze_guard_c} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Wind Guard (km/h)</span>
            <input type="number" step="1" bind:value={draftWeather.wind_guard_kph} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Heatwave Temp (°C)</span>
            <input type="number" step="0.5" bind:value={draftWeather.heatwave_temp_c} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Heatwave Boost (%)</span>
            <input type="number" step="5" bind:value={draftWeather.heatwave_boost_pct} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <div class="col-span-2 space-y-2 rounded-lg border border-slate-800 bg-slate-950/60 p-3">
            <label class="flex items-center gap-2 font-medium text-slate-200">
              <input type="checkbox" bind:checked={draftUseSystemTz} />
              Use Host System Timezone (automatic DST)
            </label>
            {#if draftUseSystemTz}
              <p class="text-[11px] text-slate-400">
                Active: <span class="font-mono text-emerald-300">{systemInfo?.datetime.timezone_label ?? 'System Auto'}</span>
              </p>
            {:else}
              <label class="block">
                <span class="text-slate-400">Manual UTC Offset (minutes, e.g. 600 = UTC+10:00)</span>
                <input type="number" step="30" bind:value={draftTimezoneOffset} class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5" />
              </label>
            {/if}
          </div>
        </div>
      </div>

      <div class="flex justify-end border-t border-slate-800/80 pt-4">
        <button
          onclick={saveWeatherSettings}
          class="rounded-lg bg-sky-500 px-4 py-2 font-semibold text-slate-950 hover:bg-sky-400"
        >
          Save Weather Settings
        </button>
      </div>
    </div>

    <!-- Home Assistant MQTT Settings (Auth + TLS) -->
    <div class="flex flex-col justify-between space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <div class="space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="text-base font-semibold">Home Assistant MQTT Auto-Discovery</h2>
          <span
            class="rounded-full px-2.5 py-0.5 text-[11px] font-medium {systemInfo?.mqtt_connected
              ? 'bg-emerald-500/20 text-emerald-300'
              : 'bg-slate-800 text-slate-400'}"
          >
            {systemInfo?.mqtt_connected ? 'Connected' : draftMqtt.enabled ? 'Disconnected' : 'Disabled'}
          </span>
        </div>

        {#if mqttNotice}
          <div class="rounded bg-emerald-500/15 px-2.5 py-1.5 text-[11px] text-emerald-300">
            {mqttNotice}
          </div>
        {/if}

        {#if systemInfo?.mqtt_last_error}
          <div class="rounded border border-rose-500/40 bg-rose-950/50 px-2.5 py-1.5 text-[11px] text-rose-200">
            Broker error: {systemInfo.mqtt_last_error}
          </div>
        {/if}

        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={draftMqtt.enabled} /> Enable Home Assistant MQTT Bridge
        </label>

        <div class="grid grid-cols-2 gap-3">
          <label>
            <span class="text-slate-400">Broker Host</span>
            <input type="text" bind:value={draftMqtt.host} placeholder="homeassistant.local" class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Port</span>
            <input type="number" min={1} max={65535} bind:value={draftMqtt.port} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Username</span>
            <input
              type="text"
              autocomplete="off"
              value={draftMqtt.username ?? ''}
              oninput={(e) => {
                draftMqtt.username = (e.currentTarget as HTMLInputElement).value;
              }}
              placeholder="mqtt-user (optional)"
              class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5"
            />
          </label>
          <label>
            <div class="flex items-center justify-between">
              <span class="text-slate-400">Password</span>
              <button
                type="button"
                onclick={() => (showMqttPassword = !showMqttPassword)}
                class="text-[10px] text-sky-400 hover:underline"
              >
                {showMqttPassword ? 'Hide' : 'Show'}
              </button>
            </div>
            <input
              type={showMqttPassword ? 'text' : 'password'}
              autocomplete="new-password"
              value={draftMqtt.password ?? ''}
              oninput={(e) => {
                draftMqtt.password = (e.currentTarget as HTMLInputElement).value;
              }}
              placeholder="••••••••"
              class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5"
            />
          </label>
          <label>
            <span class="text-slate-400">Discovery Prefix</span>
            <input type="text" bind:value={draftMqtt.discovery_prefix} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">Base Topic</span>
            <input type="text" bind:value={draftMqtt.base_topic} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label class="col-span-2">
            <span class="text-slate-400">Client ID</span>
            <input type="text" bind:value={draftMqtt.client_id} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
        </div>

        <!-- TLS Settings -->
        <div class="space-y-2 rounded-lg border border-slate-800 bg-slate-950/60 p-3">
          <label class="flex items-center gap-2 font-medium text-slate-200">
            <input
              type="checkbox"
              checked={draftMqtt.use_tls}
              onchange={(e) => onToggleTls((e.currentTarget as HTMLInputElement).checked)}
            />
            Use TLS (MQTTS / rustls)
          </label>

          {#if draftMqtt.use_tls}
            <label class="flex items-center gap-2 text-amber-300/90">
              <input type="checkbox" bind:checked={draftMqtt.tls_insecure_skip_verify} />
              Skip TLS certificate verification (for self-signed LAN brokers)
            </label>

            {#if !draftMqtt.tls_insecure_skip_verify}
              <label class="block">
                <span class="text-slate-400">Custom CA Certificate PEM (optional — leave blank for system root CAs)</span>
                <textarea
                  rows={3}
                  value={draftMqtt.tls_ca_pem ?? ''}
                  oninput={(e) => {
                    draftMqtt.tls_ca_pem = (e.currentTarget as HTMLTextAreaElement).value;
                  }}
                  placeholder="-----BEGIN CERTIFICATE-----&#10;...&#10;-----END CERTIFICATE-----"
                  class="mt-1 w-full rounded border border-slate-700 bg-slate-900 p-2 font-mono text-[11px]"
                ></textarea>
              </label>
            {/if}
          {/if}
        </div>
      </div>

      <div class="flex justify-end border-t border-slate-800/80 pt-4">
        <button
          onclick={saveMqttSettings}
          class="rounded-lg bg-emerald-500 px-4 py-2 font-semibold text-slate-950 hover:bg-emerald-400"
        >
          Save MQTT Settings
        </button>
      </div>
    </div>
  </section>
</div>
