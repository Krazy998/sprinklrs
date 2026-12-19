<script lang="ts">
  import { apiFetch } from '../lib/api';
  import type {
    BlackoutWindow,
    MqttSettings,
    SensorSettings,
    SystemInfoResponse,
    SystemSettings,
    TlsSettings,
    WeatherPolicy,
    ZoneConfig,
  } from '../lib/types';
  import HelpTip from './HelpTip.svelte';

  interface Props {
    zones: ZoneConfig[];
    settings: SystemSettings;
    systemInfo: SystemInfoResponse | null;
    onRefresh: () => void;
  }

  let { zones, settings, systemInfo, onRefresh }: Props = $props();

  const FALLBACK_TIMEZONES = [
    'UTC',
    'Australia/Sydney',
    'Australia/Melbourne',
    'Australia/Brisbane',
    'Australia/Adelaide',
    'Australia/Perth',
    'Pacific/Auckland',
    'America/New_York',
    'America/Chicago',
    'America/Denver',
    'America/Los_Angeles',
    'Europe/London',
    'Europe/Berlin',
    'Europe/Paris',
    'Asia/Tokyo',
    'Asia/Singapore',
  ];

  function getAllTimezones(): string[] {
    try {
      const intl = Intl as typeof Intl & { supportedValuesOf?: (key: string) => string[] };
      if (typeof intl.supportedValuesOf === 'function') {
        const list = intl.supportedValuesOf('timeZone');
        if (list.length > 0) return ['UTC', ...list.filter((tz) => tz !== 'UTC')];
      }
    } catch {
      // fallback below
    }
    return FALLBACK_TIMEZONES;
  }

  function formatTzOption(tz: string): string {
    try {
      const parts = new Intl.DateTimeFormat('en-US', {
        timeZone: tz,
        timeZoneName: 'shortOffset',
      }).formatToParts(new Date());
      const offset = parts.find((p) => p.type === 'timeZoneName')?.value ?? '';
      return offset ? `${tz} (${offset.replace('GMT', 'UTC')})` : tz;
    } catch {
      return tz;
    }
  }

  const timezoneOptions = getAllTimezones().map((tz) => ({
    value: tz,
    label: formatTzOption(tz),
  }));

  let draftZones = $state<ZoneConfig[]>([]);
  let draftBoards = $state<number>(1);
  let draftWeather = $state<WeatherPolicy>({
    enabled: true,
    latitude: 0,
    longitude: 0,
    baseline_eto_mm: 4.5,
    pre_rain_skip_mm: 5.0,
    recent_rain_skip_mm: 10.0,
    freeze_guard_c: 2.0,
    wind_guard_kph: 30.0,
    heatwave_temp_c: 35.0,
    heatwave_boost_pct: 20,
    min_scale_pct: 0,
    max_scale_pct: 150,
  });
  let draftTimezone = $state<string>('');
  let draftMqtt = $state<MqttSettings>({
    enabled: false,
    host: '127.0.0.1',
    port: 1883,
    username: null,
    password: null,
    use_tls: false,
    tls_ca_pem: null,
    tls_insecure_skip_verify: false,
    discovery_prefix: 'homeassistant',
    base_topic: 'sprinklrs',
    client_id: 'sprinklrs-pi',
  });
  let draftSensors = $state<SensorSettings>({
    rain_enabled: false,
    rain_gpio_pin: 14,
    rain_active_low: true,
    rain_debounce_ms: 2000,
    soil_enabled: false,
    soil_gpio_pin: 15,
    soil_active_low: true,
    soil_debounce_ms: 5000,
    flow_enabled: false,
    flow_gpio_pin: 23,
    flow_pulses_per_liter: 450,
    leak_threshold_lpm: 0.5,
    burst_threshold_lpm: 60,
    flow_anomaly_tolerance_pct: 35,
  });
  let draftBlackout = $state<BlackoutWindow>({
    enabled: false,
    start_hour: 10,
    start_minute: 0,
    end_hour: 16,
    end_minute: 0,
  });
  let draftTls = $state<TlsSettings>({
    enabled: false,
    mode: 'self_signed',
    custom_cert_pem: null,
    custom_key_pem: null,
  });

  $effect(() => {
    draftZones = structuredClone($state.snapshot(zones));
  });

  $effect(() => {
    draftBoards = settings.num_boards || 1;
    draftWeather = structuredClone($state.snapshot(settings.weather));
    draftTimezone = settings.timezone ?? '';
    draftBlackout = structuredClone(
      $state.snapshot(
        settings.blackout ?? {
          enabled: false,
          start_hour: 10,
          start_minute: 0,
          end_hour: 16,
          end_minute: 0,
        }
      )
    );
    draftMqtt = structuredClone($state.snapshot(settings.mqtt));
    draftSensors = structuredClone($state.snapshot(settings.sensors));
    draftTls = structuredClone(
      $state.snapshot(
        settings.tls ?? {
          enabled: false,
          mode: 'self_signed',
          custom_cert_pem: null,
          custom_key_pem: null,
        }
      )
    );
  });

  async function onUploadCaCert(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    draftMqtt.tls_ca_pem = await file.text();
    input.value = '';
  }

  async function onUploadTlsFile(kind: 'cert' | 'key', e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    const content = await file.text();
    if (kind === 'cert') {
      draftTls.custom_cert_pem = content;
    } else {
      draftTls.custom_key_pem = content;
    }
    input.value = '';
  }

  let showMqttPassword = $state(false);
  let zonesNotice = $state<string | null>(null);
  let weatherNotice = $state<string | null>(null);
  let mqttNotice = $state<string | null>(null);
  let sensorsNotice = $state<string | null>(null);
  let tlsNotice = $state<string | null>(null);
  let tlsSwitchUrl = $state<string | null>(null);
  let currentPassword = $state('');
  let newPassword = $state('');
  let confirmPassword = $state('');
  let passwordBusy = $state(false);
  let passwordNotice = $state<string | null>(null);
  let passwordError = $state<string | null>(null);
  let backupNotice = $state<string | null>(null);
  let backupBusy = $state(false);
  let errorNotice = $state<string | null>(null);

  interface RestoreResp {
    zones_restored: number;
    programs_restored: number;
    num_boards: number;
  }

  async function onRestoreBackupFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    errorNotice = null;
    backupNotice = null;
    backupBusy = true;
    try {
      const text = await file.text();
      const parsed = JSON.parse(text);
      const res = await apiFetch<RestoreResp>('/api/config/restore', {
        method: 'POST',
        body: JSON.stringify(parsed),
      });
      backupNotice = `Restored ${res.zones_restored} zones, ${res.programs_restored} programs (${res.num_boards} board${res.num_boards === 1 ? '' : 's'})`;
      onRefresh();
    } catch (err) {
      errorNotice = err instanceof Error ? err.message : 'Failed to restore backup file';
    } finally {
      backupBusy = false;
      input.value = '';
    }
  }

  async function saveBoards(numBoards: number) {
    errorNotice = null;
    zonesNotice = null;
    try {
      await apiFetch('/api/settings/boards', {
        method: 'PUT',
        body: JSON.stringify({ num_boards: numBoards }),
      });
      zonesNotice = `Updated hardware to ${numBoards} board${numBoards > 1 ? 's' : ''} (${numBoards * 8} stations)`;
      onRefresh();
    } catch (e) {
      errorNotice = e instanceof Error ? e.message : 'Failed to update station boards';
    }
  }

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
          timezone: draftTimezone ? draftTimezone : null,
          weather: draftWeather,
          blackout: draftBlackout,
        }),
      });
      weatherNotice = 'Saved weather, timezone & blackout settings';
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

  async function saveSensorSettings() {
    errorNotice = null;
    sensorsNotice = null;
    try {
      await apiFetch('/api/settings/sensors', {
        method: 'PUT',
        body: JSON.stringify(draftSensors),
      });
      sensorsNotice = 'Saved sensor settings & reloaded GPIO driver live';
      onRefresh();
    } catch (e) {
      errorNotice = e instanceof Error ? e.message : 'Failed to save sensor settings';
    }
  }

  interface TlsSaveResponse {
    settings: SystemSettings;
    tls_active: boolean;
    restart_required: boolean;
    auto_restarting: boolean;
  }

  async function saveTlsSettings() {
    errorNotice = null;
    tlsNotice = null;
    tlsSwitchUrl = null;
    try {
      const payload: TlsSettings = {
        ...draftTls,
        custom_cert_pem: draftTls.custom_cert_pem?.trim() ? draftTls.custom_cert_pem.trim() : null,
        custom_key_pem: draftTls.custom_key_pem?.trim() ? draftTls.custom_key_pem.trim() : null,
      };
      const resp = await apiFetch<TlsSaveResponse>('/api/settings/tls', {
        method: 'PUT',
        body: JSON.stringify(payload),
      });
      const targetProto = resp.settings.tls.enabled ? 'https:' : 'http:';
      if (resp.restart_required) {
        if (typeof window !== 'undefined' && window.location.protocol !== targetProto) {
          tlsSwitchUrl = `${targetProto}//${window.location.host}${window.location.pathname}`;
        }
        tlsNotice = resp.auto_restarting
          ? `Saved HTTPS settings. Service is restarting under systemd — switch to ${targetProto.replace(':', '').toUpperCase()} in a few seconds.`
          : `Saved HTTPS settings. Restart the sprinklrs service to switch to ${targetProto.replace(':', '').toUpperCase()}.`;
      } else {
        tlsNotice = 'Saved HTTPS settings';
      }
      onRefresh();
    } catch (e) {
      errorNotice = e instanceof Error ? e.message : 'Failed to save HTTPS settings';
    }
  }

  async function submitPasswordChange(e: SubmitEvent) {
    e.preventDefault();
    passwordError = null;
    passwordNotice = null;

    if (newPassword.length < 8) {
      passwordError = 'New password must be at least 8 characters';
      return;
    }
    if (newPassword !== confirmPassword) {
      passwordError = 'New password and confirmation do not match';
      return;
    }

    passwordBusy = true;
    try {
      await apiFetch('/api/auth/change-password', {
        method: 'POST',
        body: JSON.stringify({
          current_password: currentPassword,
          new_password: newPassword,
        }),
      });
      currentPassword = '';
      newPassword = '';
      confirmPassword = '';
      passwordNotice = 'Admin password updated — all other sessions have been signed out';
    } catch (err) {
      passwordError = err instanceof Error ? err.message : 'Failed to update password';
    } finally {
      passwordBusy = false;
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
    <div class="mb-4 flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-base font-semibold">Zones & Hard Safety Fuses</h2>
        <p class="text-xs text-slate-400">
          Edit multiple zones below and save all changes at once. Hover any <span class="font-semibold text-slate-300">?</span> for details.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        {#if zonesNotice}
          <span class="rounded-md bg-emerald-500/15 px-2.5 py-1 text-xs text-emerald-300">
            {zonesNotice}
          </span>
        {/if}
        <label class="flex items-center gap-2 text-xs">
          <span class="text-slate-400">
            OSPi Expansion Boards
            <HelpTip text="Each 74HC595 shift-register board adds 8 irrigation stations (Main OSPi = 1 board / 8 stations; add 1 board per 8-zone expansion or 2 per 16-zone expansion, up to 72 stations). Applies immediately without restarting; reducing boards hides higher zones while keeping their saved names." />
          </span>
          <select
            value={draftBoards}
            onchange={(e) => saveBoards(Number((e.currentTarget as HTMLSelectElement).value))}
            class="rounded-md border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs font-medium text-slate-100"
          >
            {#each [1, 2, 3, 4, 5, 6, 7, 8, 9] as b}
              <option value={b}>
                {b} {b === 1 ? 'Board' : 'Boards'} ({b * 8} stations)
              </option>
            {/each}
          </select>
        </label>
      </div>
    </div>

    <div class="overflow-x-auto">
      <table class="w-full text-left text-xs">
        <thead class="border-b border-slate-800 text-slate-400">
          <tr>
            <th class="py-2">ID</th>
            <th class="py-2">Name</th>
            <th class="py-2">
              Role
              <HelpTip text="Standard: normal irrigation solenoid. Master Valve: opens automatically whenever any standard zone runs. Pump Start: energizes a pump relay while watering." />
            </th>
            <th class="py-2">
              Category
              <HelpTip text="Visual zone tag shown on the Dashboard (Lawn, Drip, Garden, Veggies, Trees, Other)." />
            </th>
            <th class="py-2">
              Group
              <HelpTip text="Concurrency group (0–15). Zones in the same group run one at a time (sequentially). Zones in different groups can run simultaneously (concurrently) if your water supply has enough pressure." />
            </th>
            <th class="py-2">
              Max Fuse (s)
              <HelpTip text="Hard per-zone safety cutoff in seconds. Independent of schedules, the controller forcibly shuts off this valve if it ever runs continuously past this limit — preventing flooded yards or stuck-on runs. Example: 3600 = 1 hour." />
            </th>
            <th class="py-2">
              Expected L/min
              <HelpTip text="Optional normal flow rate for this zone when the pulse flow meter is enabled. If flow stays outside ±tolerance% for 10s (after a 15s startup window), a low-flow (clog/dead solenoid) or high-flow (broken head) anomaly is flagged. Leave blank to disable." />
            </th>
            <th class="py-2">
              Master On/Off (s)
              <HelpTip text="Lead/lag timing for the Master Valve or Pump Start. Negative On (e.g. -5) opens the master valve 5s BEFORE this zone. Negative Off (e.g. -5) closes the master valve 5s BEFORE this zone finishes to relieve line pressure; positive Off keeps it open after." />
            </th>
            <th class="py-2 text-center">
              No Wx
              <HelpTip text="Ignore Weather: keeps this zone at 100% regardless of Open-Meteo ETo scaling (great for greenhouses or covered patios)." />
            </th>
            <th class="py-2 text-center">
              No Rain
              <HelpTip text="Ignore Rain/Soil Sensor: lets this zone run even when the physical rain or soil moisture sensor is wet." />
            </th>
            <th class="py-2 text-center">
              Enabled
              <HelpTip text="Uncheck to hide unused stations from the Dashboard and block any manual or scheduled watering on that output." />
            </th>
          </tr>
        </thead>
        <tbody class="divide-y divide-slate-800/70">
          {#each draftZones as z (z.id)}
            {@const isAux = z.role !== 'standard'}
            <tr class={isAux ? 'bg-indigo-950/15' : ''}>
              <td class="py-2 pr-2 font-mono text-slate-300">Z{z.id}</td>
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
                {#if isAux}
                  <span
                    class="inline-block rounded-full border border-indigo-500/30 bg-indigo-500/15 px-2 py-0.5 text-[10px] font-medium text-indigo-300"
                    title="Auxiliary output — opens automatically whenever a standard zone runs and is not shown as an irrigation zone"
                  >
                    Auto · {z.role === 'master_valve' ? 'Master' : 'Pump'}
                  </span>
                {:else}
                  <select
                    bind:value={z.category}
                    class="rounded border border-slate-700 bg-slate-950 px-2 py-1"
                  >
                    <option value="lawn">🌿 Lawn</option>
                    <option value="drip">💧 Drip</option>
                    <option value="garden">🌺 Garden</option>
                    <option value="veggies">🥕 Veggies</option>
                    <option value="trees">🌳 Trees</option>
                    <option value="other">🚿 Other</option>
                  </select>
                {/if}
              </td>
              <td class="py-2 pr-2">
                {#if isAux}
                  <span class="text-slate-600" title="Concurrency groups only apply to standard irrigation zones">—</span>
                {:else}
                  <input
                    type="number"
                    min={0}
                    max={15}
                    bind:value={z.group_id}
                    class="w-14 rounded border border-slate-700 bg-slate-950 px-2 py-1"
                  />
                {/if}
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
              <td class="py-2 pr-2">
                {#if isAux}
                  <span class="text-slate-600" title="Per-zone flow checks only apply to standard irrigation zones">—</span>
                {:else}
                  <input
                    type="number"
                    min={0}
                    max={200}
                    step="0.5"
                    placeholder="Off"
                    value={z.expected_flow_lpm ?? ''}
                    oninput={(e) => {
                      const raw = (e.currentTarget as HTMLInputElement).value.trim();
                      const parsed = Number(raw);
                      z.expected_flow_lpm = raw === '' || !Number.isFinite(parsed) || parsed <= 0 ? null : parsed;
                    }}
                    aria-label="Expected flow L/min"
                    class="w-16 rounded border border-slate-700 bg-slate-950 px-1.5 py-1"
                  />
                {/if}
              </td>
              <td class="py-2 pr-2">
                {#if isAux}
                  <span class="text-slate-600" title="Configure lead/lag offsets on each standard irrigation zone">—</span>
                {:else}
                  <div class="flex items-center gap-1">
                    <input
                      type="number"
                      min={-120}
                      max={120}
                      bind:value={z.master_on_offset_secs}
                      aria-label="Master valve on offset seconds"
                      class="w-14 rounded border border-slate-700 bg-slate-950 px-1.5 py-1"
                    />
                    <span class="text-slate-500">/</span>
                    <input
                      type="number"
                      min={-120}
                      max={120}
                      bind:value={z.master_off_offset_secs}
                      aria-label="Master valve off offset seconds"
                      class="w-14 rounded border border-slate-700 bg-slate-950 px-1.5 py-1"
                    />
                  </div>
                {/if}
              </td>
              <td class="py-2 text-center">
                {#if isAux}
                  <span class="text-slate-600">—</span>
                {:else}
                  <input type="checkbox" bind:checked={z.ignore_weather} aria-label="Ignore weather" />
                {/if}
              </td>
              <td class="py-2 text-center">
                {#if isAux}
                  <span class="text-slate-600">—</span>
                {:else}
                  <input type="checkbox" bind:checked={z.ignore_rain_sensor} aria-label="Ignore rain sensor" />
                {/if}
              </td>
              <td class="py-2 text-center">
                <input type="checkbox" bind:checked={z.enabled} aria-label="Enable zone" />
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
    <!-- Weather & Timezone Settings -->
    <div class="flex flex-col justify-between space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <div class="space-y-3">
        <div class="flex items-center justify-between">
          <h2 class="text-base font-semibold">Open-Meteo Smart Weather & Timezone</h2>
          {#if weatherNotice}
            <span class="rounded bg-emerald-500/15 px-2 py-0.5 text-[11px] text-emerald-300">
              {weatherNotice}
            </span>
          {/if}
        </div>

        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={draftWeather.enabled} />
          <span>Enable Predictive ETo Scaling & Guards</span>
          <HelpTip text="Fetches free hourly/daily forecasts from Open-Meteo (no API key required) to scale watering durations by evapotranspiration (ETo) and skip watering before rain, freeze, or high winds." />
        </label>

        <div class="grid grid-cols-2 gap-3">
          <label>
            <span class="text-slate-400">
              Latitude
              <HelpTip text="Your property latitude in decimal degrees (negative for Southern Hemisphere, e.g. -33.8688 for Sydney). Used for local forecasts and sunrise/sunset triggers." />
            </span>
            <input type="number" step="0.0001" bind:value={draftWeather.latitude} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Longitude
              <HelpTip text="Your property longitude in decimal degrees (negative for West, positive for East, e.g. 151.2093 for Sydney)." />
            </span>
            <input type="number" step="0.0001" bind:value={draftWeather.longitude} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Baseline ETo (mm/day)
              <HelpTip text="Reference daily FAO-56 evapotranspiration that equals 100% watering. Higher forecasted ETo scales runs above 100%; cooler/cloudier days scale runs down automatically." />
            </span>
            <input type="number" step="0.1" bind:value={draftWeather.baseline_eto_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Pre-Rain Skip (mm)
              <HelpTip text="Skips scheduled watering when Open-Meteo forecasts at least this many millimeters of rain over the next 24 hours." />
            </span>
            <input type="number" step="0.5" bind:value={draftWeather.pre_rain_skip_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Recent Rain Skip (48h mm)
              <HelpTip text="Skips scheduled watering when total observed rainfall over the previous 48 hours (Open-Meteo past_days=2) meets or exceeds this threshold. Set to 0 to disable." />
            </span>
            <input type="number" min={0} step="0.5" bind:value={draftWeather.recent_rain_skip_mm} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Freeze Guard (°C)
              <HelpTip text="Automatically skips scheduled runs if temperature drops to or below this threshold, preventing ice slicks and frozen pipes." />
            </span>
            <input type="number" step="0.5" bind:value={draftWeather.freeze_guard_c} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Wind Guard (km/h)
              <HelpTip text="Skips scheduled watering when wind speed meets or exceeds this cutoff to avoid spray drift and wasted water." />
            </span>
            <input type="number" step="1" bind:value={draftWeather.wind_guard_kph} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Heatwave Temp (°C)
              <HelpTip text="When forecasted daily high temperature reaches or exceeds this threshold, the Heatwave Boost percentage is added to watering duration." />
            </span>
            <input type="number" step="0.5" bind:value={draftWeather.heatwave_temp_c} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Heatwave Boost (%)
              <HelpTip text="Extra watering percentage added during heatwaves (e.g. +20% on top of ETo scaling, capped at max scale)." />
            </span>
            <input type="number" step="5" bind:value={draftWeather.heatwave_boost_pct} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>

          <label class="col-span-2">
            <span class="text-slate-400">
              Controller Timezone
              <HelpTip text="Choose 'Auto' to follow your Raspberry Pi's OS timezone (with automatic Daylight Saving Time), or select any IANA timezone directly — both handle DST automatically." />
            </span>
            <select
              bind:value={draftTimezone}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-100"
            >
              <option value="">
                Auto — Host System Timezone ({systemInfo?.datetime.timezone_label ?? 'System Auto'})
              </option>
              {#each timezoneOptions as tz}
                <option value={tz.value}>{tz.label}</option>
              {/each}
            </select>
          </label>
        </div>

        <!-- Watering Blackout Window -->
        <div class="space-y-2 rounded-lg border border-slate-800 bg-slate-950/60 p-3">
          <label class="flex items-center gap-2 font-medium text-slate-200">
            <input type="checkbox" bind:checked={draftBlackout.enabled} />
            <span>Watering Blackout Window (Council Restrictions)</span>
            <HelpTip text="Blocks scheduled programs from starting during this local time window (for example 10:00–16:00 daytime watering restrictions). Supports both daytime and overnight windows. Manual quick-runs still work." />
          </label>
          {#if draftBlackout.enabled}
            <div class="grid grid-cols-2 gap-3 pt-1">
              <div>
                <span class="text-slate-400">From (HH:MM)</span>
                <div class="mt-1 flex items-center gap-1">
                  <input type="number" min={0} max={23} bind:value={draftBlackout.start_hour} aria-label="Blackout start hour" class="w-16 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-center" />
                  <span class="text-slate-500">:</span>
                  <input type="number" min={0} max={59} bind:value={draftBlackout.start_minute} aria-label="Blackout start minute" class="w-16 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-center" />
                </div>
              </div>
              <div>
                <span class="text-slate-400">Until (HH:MM)</span>
                <div class="mt-1 flex items-center gap-1">
                  <input type="number" min={0} max={23} bind:value={draftBlackout.end_hour} aria-label="Blackout end hour" class="w-16 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-center" />
                  <span class="text-slate-500">:</span>
                  <input type="number" min={0} max={59} bind:value={draftBlackout.end_minute} aria-label="Blackout end minute" class="w-16 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-center" />
                </div>
              </div>
            </div>
          {/if}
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
          <input type="checkbox" bind:checked={draftMqtt.enabled} />
          <span>Enable Home Assistant MQTT Bridge</span>
          <HelpTip text="Publishes native Home Assistant valve, switch, button, number, sensor, binary_sensor, and update entities automatically with LWT online/offline availability." />
        </label>

        <div class="grid grid-cols-2 gap-3">
          <label>
            <span class="text-slate-400">
              Broker Host
              <HelpTip text="IP address or hostname of your MQTT broker (e.g. homeassistant.local or 192.168.1.50)." />
            </span>
            <input type="text" bind:value={draftMqtt.host} placeholder="homeassistant.local" class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Port
              <HelpTip text="MQTT broker TCP port: typically 1883 for plain MQTT or 8883 for TLS-encrypted MQTTS." />
            </span>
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
            <span class="text-slate-400">
              Discovery Prefix
              <HelpTip text="Home Assistant's MQTT discovery topic prefix. Almost always 'homeassistant' unless customized in HA configuration." />
            </span>
            <input type="text" bind:value={draftMqtt.discovery_prefix} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label>
            <span class="text-slate-400">
              Base Topic
              <HelpTip text="Root topic namespace for live zone states, commands, and LWT availability (default: 'sprinklrs')." />
            </span>
            <input type="text" bind:value={draftMqtt.base_topic} class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2 py-1.5" />
          </label>
          <label class="col-span-2">
            <span class="text-slate-400">
              Client ID
              <HelpTip text="Unique identifier sent to the MQTT broker. If two devices share the same Client ID, the broker disconnects the older one." />
            </span>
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
            <span>Use TLS (MQTTS / rustls)</span>
            <HelpTip text="Encrypts the MQTT connection with TLS (usually port 8883). Uses system root CAs by default, or provide a custom CA certificate below." />
          </label>

          {#if draftMqtt.use_tls}
            <label class="flex items-center gap-2 text-amber-300/90">
              <input type="checkbox" bind:checked={draftMqtt.tls_insecure_skip_verify} />
              <span>Skip TLS certificate verification</span>
              <HelpTip text="Allows connecting to a local broker using a self-signed certificate without uploading its CA cert. Recommended only on trusted private LANs." />
            </label>

            {#if !draftMqtt.tls_insecure_skip_verify}
              <div class="space-y-1.5">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="text-slate-400">Custom CA Certificate PEM (optional — leave blank for system root CAs)</span>
                  <div class="flex items-center gap-2">
                    <label class="cursor-pointer rounded border border-slate-700 bg-slate-800 px-2 py-0.5 text-[11px] font-medium text-sky-300 hover:bg-slate-700">
                      Load .crt / .pem
                      <input type="file" accept=".pem,.crt,.cer,text/plain" onchange={onUploadCaCert} class="hidden" />
                    </label>
                    {#if draftMqtt.tls_ca_pem}
                      <button
                        type="button"
                        onclick={() => (draftMqtt.tls_ca_pem = null)}
                        class="text-[11px] text-rose-400 hover:underline"
                      >
                        Clear
                      </button>
                    {/if}
                  </div>
                </div>
                <textarea
                  rows={4}
                  value={draftMqtt.tls_ca_pem ?? ''}
                  oninput={(e) => {
                    draftMqtt.tls_ca_pem = (e.currentTarget as HTMLTextAreaElement).value;
                  }}
                  placeholder="-----BEGIN CERTIFICATE-----&#10;...&#10;-----END CERTIFICATE-----"
                  class="w-full rounded border border-slate-700 bg-slate-900 p-2 font-mono text-[11px]"
                ></textarea>
              </div>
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

  <!-- GPIO Sensors & Pulse Flow Meter Card -->
  <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
    <div class="mb-4 flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-base font-semibold">GPIO Sensors & Pulse Flow Meter</h2>
        <p class="text-xs text-slate-400">
          Enable or disable physical rain, soil moisture, and Hall-effect pulse flow sensors. Changes hot-reload immediately and show as Disabled on the Dashboard when turned off.
        </p>
      </div>
      {#if sensorsNotice}
        <span class="rounded-md bg-emerald-500/15 px-2.5 py-1 text-xs text-emerald-300">
          {sensorsNotice}
        </span>
      {/if}
    </div>

    <div class="grid gap-4 md:grid-cols-3">
      <!-- Rain Sensor -->
      <div class="space-y-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4">
        <div class="flex items-center justify-between">
          <label class="flex items-center gap-2 font-semibold text-slate-100">
            <input type="checkbox" bind:checked={draftSensors.rain_enabled} />
            <span>Rain Sensor</span>
            <HelpTip text="Physical rain switch wired to a Raspberry Pi GPIO pin. When enabled and wet, scheduled watering is automatically paused/skipped for zones that do not ignore the rain sensor." />
          </label>
          <span
            class="rounded-full px-2 py-0.5 text-[10px] font-medium {draftSensors.rain_enabled
              ? 'bg-emerald-500/20 text-emerald-300'
              : 'bg-slate-800 text-slate-400'}"
          >
            {draftSensors.rain_enabled ? 'Enabled' : 'Disabled'}
          </span>
        </div>

        <div class="grid grid-cols-2 gap-2.5 {draftSensors.rain_enabled ? '' : 'opacity-50'}">
          <label>
            <span class="text-slate-400">BCM GPIO Pin</span>
            <input
              type="number"
              min={0}
              max={27}
              bind:value={draftSensors.rain_gpio_pin}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label>
            <span class="text-slate-400">
              Debounce (ms)
              <HelpTip text="How long the rain contact must remain triggered before switching state, filtering out electrical noise or splashes." />
            </span>
            <input
              type="number"
              min={0}
              max={60000}
              step={100}
              bind:value={draftSensors.rain_debounce_ms}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label class="col-span-2 flex items-center gap-2 text-slate-300">
            <input type="checkbox" bind:checked={draftSensors.rain_active_low} />
            <span>Active-LOW contact (closed to GND = raining)</span>
          </label>
        </div>
      </div>

      <!-- Soil Moisture Sensor -->
      <div class="space-y-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4">
        <div class="flex items-center justify-between">
          <label class="flex items-center gap-2 font-semibold text-slate-100">
            <input type="checkbox" bind:checked={draftSensors.soil_enabled} />
            <span>Soil Moisture Sensor</span>
            <HelpTip text="Digital soil moisture threshold input. When enabled and reporting wet soil, scheduled watering is inhibited until the soil dries out." />
          </label>
          <span
            class="rounded-full px-2 py-0.5 text-[10px] font-medium {draftSensors.soil_enabled
              ? 'bg-emerald-500/20 text-emerald-300'
              : 'bg-slate-800 text-slate-400'}"
          >
            {draftSensors.soil_enabled ? 'Enabled' : 'Disabled'}
          </span>
        </div>

        <div class="grid grid-cols-2 gap-2.5 {draftSensors.soil_enabled ? '' : 'opacity-50'}">
          <label>
            <span class="text-slate-400">BCM GPIO Pin</span>
            <input
              type="number"
              min={0}
              max={27}
              bind:value={draftSensors.soil_gpio_pin}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label>
            <span class="text-slate-400">
              Debounce (ms)
              <HelpTip text="Sustained time required before the soil moisture state changes." />
            </span>
            <input
              type="number"
              min={0}
              max={60000}
              step={100}
              bind:value={draftSensors.soil_debounce_ms}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label class="col-span-2 flex items-center gap-2 text-slate-300">
            <input type="checkbox" bind:checked={draftSensors.soil_active_low} />
            <span>Active-LOW contact (closed to GND = wet)</span>
          </label>
        </div>
      </div>

      <!-- Pulse Flow Meter -->
      <div class="space-y-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4">
        <div class="flex items-center justify-between">
          <label class="flex items-center gap-2 font-semibold text-slate-100">
            <input type="checkbox" bind:checked={draftSensors.flow_enabled} />
            <span>Pulse Flow Meter</span>
            <HelpTip text="Interrupt-driven Hall-effect or reed-switch water flow meter. Measures live L/min, totals water per zone run, and guards against idle leaks and pipe bursts." />
          </label>
          <span
            class="rounded-full px-2 py-0.5 text-[10px] font-medium {draftSensors.flow_enabled
              ? 'bg-emerald-500/20 text-emerald-300'
              : 'bg-slate-800 text-slate-400'}"
          >
            {draftSensors.flow_enabled ? 'Enabled' : 'Disabled'}
          </span>
        </div>

        <div class="grid grid-cols-2 gap-2.5 {draftSensors.flow_enabled ? '' : 'opacity-50'}">
          <label>
            <span class="text-slate-400">BCM GPIO Pin</span>
            <input
              type="number"
              min={0}
              max={27}
              bind:value={draftSensors.flow_gpio_pin}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label>
            <span class="text-slate-400">
              Pulses / Liter
              <HelpTip text="Calibration constant for your flow meter (K-factor × 60). Common values: YF-S201 ≈ 450 pulses/L, YF-B10 ≈ 396 pulses/L, 1-inch Hunter HC ≈ 100 pulses/L. Check your flow meter datasheet." />
            </span>
            <input
              type="number"
              min={1}
              max={100000}
              step="0.5"
              bind:value={draftSensors.flow_pulses_per_liter}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label>
            <span class="text-slate-400">
              Leak Alarm (L/min)
              <HelpTip text="Triggers a leak alarm if flow stays at or above this rate for 10 consecutive seconds while all valves are closed (after a 15-second post-shutoff settling grace period). Set to 0 to disable." />
            </span>
            <input
              type="number"
              min={0}
              max={100}
              step="0.1"
              bind:value={draftSensors.leak_threshold_lpm}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label>
            <span class="text-slate-400">
              Burst Cutoff (L/min)
              <HelpTip text="Shuts off all valves if flow during an active run stays at or above this threshold for 5 consecutive seconds (ignoring brief empty-pipe fill surges)." />
            </span>
            <input
              type="number"
              min={1}
              max={500}
              step="1"
              bind:value={draftSensors.burst_threshold_lpm}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
          <label class="col-span-2">
            <span class="text-slate-400">
              Zone Anomaly Tolerance (±%)
              <HelpTip text="Allowed ±% deviation from each zone's configured Expected L/min (set in the Zones table above) before raising a low-flow or high-flow anomaly alarm." />
            </span>
            <input
              type="number"
              min={5}
              max={90}
              step={5}
              bind:value={draftSensors.flow_anomaly_tolerance_pct}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-900 px-2 py-1.5"
            />
          </label>
        </div>
      </div>
    </div>

    <div class="mt-4 flex justify-end border-t border-slate-800/80 pt-4">
      <button
        onclick={saveSensorSettings}
        class="rounded-lg bg-cyan-500 px-4 py-2 font-semibold text-slate-950 hover:bg-cyan-400"
      >
        Save Sensor Settings
      </button>
    </div>
  </section>

  <!-- HTTPS / TLS Web Server & Admin Password Security -->
  <section class="grid gap-6 lg:grid-cols-2">
    <!-- HTTPS / TLS Web Server -->
    <div class="flex flex-col justify-between space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
      <div class="space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="text-base font-semibold">HTTPS / TLS Web Server</h2>
          <span
            class="rounded-full px-2.5 py-0.5 text-[11px] font-medium {systemInfo?.tls_active
              ? 'bg-emerald-500/20 text-emerald-300'
              : 'bg-slate-800 text-slate-400'}"
          >
            {systemInfo?.tls_active ? 'HTTPS Active' : 'HTTP Active'}
          </span>
        </div>

        {#if tlsNotice}
          <div class="space-y-1.5 rounded border border-emerald-500/30 bg-emerald-500/15 px-3 py-2 text-[11px] text-emerald-200">
            <p>{tlsNotice}</p>
            {#if tlsSwitchUrl}
              <a
                href={tlsSwitchUrl}
                class="inline-block font-semibold text-emerald-300 underline hover:text-emerald-200"
              >
                Open {tlsSwitchUrl} →
              </a>
            {/if}
          </div>
        {/if}

        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={draftTls.enabled} />
          <span class="font-medium text-slate-100">Enable HTTPS (TLS) for Web UI & API</span>
          <HelpTip text="Encrypts all browser logins, session cookies, REST calls, and WebSockets (wss://) with pure-Rust rustls on the existing listen port. Defaults to an auto-generated self-signed certificate, or supply your own PEM certificate and private key." />
        </label>

        {#if draftTls.enabled}
          <div class="space-y-3 rounded-lg border border-slate-800 bg-slate-950/60 p-3.5">
            <div class="space-y-1.5">
              <span class="text-slate-400">Certificate Mode</span>
              <div class="grid grid-cols-2 gap-2">
                <label
                  class="flex cursor-pointer items-center gap-2 rounded-lg border p-2.5 {draftTls.mode === 'self_signed'
                    ? 'border-emerald-500/60 bg-emerald-500/10 text-emerald-200'
                    : 'border-slate-800 bg-slate-900 text-slate-400'}"
                >
                  <input type="radio" name="tls_mode" value="self_signed" bind:group={draftTls.mode} />
                  <span>Self-Signed (Default)</span>
                </label>
                <label
                  class="flex cursor-pointer items-center gap-2 rounded-lg border p-2.5 {draftTls.mode === 'custom'
                    ? 'border-sky-500/60 bg-sky-500/10 text-sky-200'
                    : 'border-slate-800 bg-slate-900 text-slate-400'}"
                >
                  <input type="radio" name="tls_mode" value="custom" bind:group={draftTls.mode} />
                  <span>Custom Certificate (PEM)</span>
                </label>
              </div>
            </div>

            {#if draftTls.mode === 'self_signed'}
              <div class="space-y-2 text-[11px] text-slate-300">
                <p>
                  Automatically generates and persists a local ECDSA P-256 certificate in <code class="text-slate-200">{'{data_dir}/tls/'}</code> with SANs for your Pi's hostname, <code class="text-slate-200">.local</code>, and <code class="text-slate-200">localhost</code>.
                </p>
                <a
                  href="/api/settings/tls/cert"
                  download="sprinklrs.crt"
                  class="inline-flex items-center gap-1.5 rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-[11px] font-medium text-sky-300 hover:bg-slate-700"
                >
                  Download Self-Signed Certificate (.crt)
                </a>
              </div>
            {:else}
              <div class="space-y-3">
                <div class="space-y-1.5">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="text-slate-400">
                      Certificate / Fullchain PEM
                      <HelpTip text="Paste or load your X.509 certificate chain in PEM format (e.g. fullchain.pem from Let's Encrypt or your internal CA). Validated before saving." />
                    </span>
                    <div class="flex items-center gap-2">
                      <label class="cursor-pointer rounded border border-slate-700 bg-slate-800 px-2 py-0.5 text-[11px] font-medium text-sky-300 hover:bg-slate-700">
                        Load .crt / .pem
                        <input
                          type="file"
                          accept=".pem,.crt,.cer,text/plain"
                          onchange={(e) => onUploadTlsFile('cert', e)}
                          class="hidden"
                        />
                      </label>
                      {#if draftTls.custom_cert_pem}
                        <button
                          type="button"
                          onclick={() => (draftTls.custom_cert_pem = null)}
                          class="text-[11px] text-rose-400 hover:underline"
                        >
                          Clear
                        </button>
                      {/if}
                    </div>
                  </div>
                  <textarea
                    rows={4}
                    value={draftTls.custom_cert_pem ?? ''}
                    oninput={(e) => {
                      draftTls.custom_cert_pem = (e.currentTarget as HTMLTextAreaElement).value;
                    }}
                    placeholder="-----BEGIN CERTIFICATE-----&#10;...&#10;-----END CERTIFICATE-----"
                    class="w-full rounded border border-slate-700 bg-slate-900 p-2 font-mono text-[11px]"
                  ></textarea>
                </div>

                <div class="space-y-1.5">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="text-slate-400">
                      Private Key PEM
                      <HelpTip text="Matching unencrypted PKCS#8, RSA, or EC private key in PEM format (e.g. privkey.pem). Stored in SQLite and validated against your certificate before saving." />
                    </span>
                    <div class="flex items-center gap-2">
                      <label class="cursor-pointer rounded border border-slate-700 bg-slate-800 px-2 py-0.5 text-[11px] font-medium text-sky-300 hover:bg-slate-700">
                        Load .key / .pem
                        <input
                          type="file"
                          accept=".key,.pem,text/plain"
                          onchange={(e) => onUploadTlsFile('key', e)}
                          class="hidden"
                        />
                      </label>
                      {#if draftTls.custom_key_pem}
                        <button
                          type="button"
                          onclick={() => (draftTls.custom_key_pem = null)}
                          class="text-[11px] text-rose-400 hover:underline"
                        >
                          Clear
                        </button>
                      {/if}
                    </div>
                  </div>
                  <textarea
                    rows={4}
                    value={draftTls.custom_key_pem ?? ''}
                    oninput={(e) => {
                      draftTls.custom_key_pem = (e.currentTarget as HTMLTextAreaElement).value;
                    }}
                    placeholder="-----BEGIN PRIVATE KEY-----&#10;...&#10;-----END PRIVATE KEY-----"
                    class="w-full rounded border border-slate-700 bg-slate-900 p-2 font-mono text-[11px]"
                  ></textarea>
                </div>
              </div>
            {/if}
          </div>
        {/if}

        <p class="text-[11px] text-slate-500">
          Toggling HTTP ↔ HTTPS restarts the web server on the same port. When running under systemd on Raspberry Pi, the service restarts automatically once valves are idle.
        </p>
      </div>

      <div class="flex justify-end border-t border-slate-800/80 pt-4">
        <button
          onclick={saveTlsSettings}
          class="rounded-lg bg-emerald-500 px-4 py-2 font-semibold text-slate-950 hover:bg-emerald-400"
        >
          Save HTTPS Settings
        </button>
      </div>
    </div>

    <!-- Admin Password & Security -->
    <form
      onsubmit={submitPasswordChange}
      class="flex flex-col justify-between space-y-4 rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs"
    >
      <div class="space-y-3">
        <div>
          <h2 class="text-base font-semibold">Admin Password & Recovery</h2>
          <p class="text-xs text-slate-400">
            Update the administrator password (Argon2id hashed). Changing your password automatically signs out all other active sessions.
          </p>
        </div>

        {#if passwordNotice}
          <div class="rounded border border-emerald-500/30 bg-emerald-500/15 px-3 py-2 text-[11px] text-emerald-200">
            {passwordNotice}
          </div>
        {/if}

        {#if passwordError}
          <div class="rounded border border-rose-500/40 bg-rose-950/50 px-3 py-2 text-[11px] text-rose-200">
            {passwordError}
          </div>
        {/if}

        <div class="space-y-2.5">
          <label class="block">
            <span class="text-slate-400">Current Password</span>
            <input
              type="password"
              autocomplete="current-password"
              required
              bind:value={currentPassword}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs"
            />
          </label>
          <label class="block">
            <span class="text-slate-400">New Password (minimum 8 characters)</span>
            <input
              type="password"
              autocomplete="new-password"
              required
              minlength={8}
              bind:value={newPassword}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs"
            />
          </label>
          <label class="block">
            <span class="text-slate-400">Confirm New Password</span>
            <input
              type="password"
              autocomplete="new-password"
              required
              minlength={8}
              bind:value={confirmPassword}
              class="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs"
            />
          </label>
        </div>

        <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3 text-[11px] text-slate-400">
          <p class="font-semibold text-slate-300">Locked out? Reset from Raspberry Pi SSH:</p>
          <pre class="mt-1.5 overflow-x-auto rounded bg-slate-900 p-2 font-mono text-[10px] text-emerald-300">sudo systemctl stop sprinklrs &amp;&amp; sudo -u sprinkler /opt/sprinklrs/sprinklrs --data-dir /var/lib/sprinklrs --reset-admin &amp;&amp; sudo systemctl start sprinklrs</pre>
        </div>
      </div>

      <div class="flex justify-end border-t border-slate-800/80 pt-4">
        <button
          type="submit"
          disabled={passwordBusy}
          class="rounded-lg bg-amber-400 px-4 py-2 font-semibold text-slate-950 hover:bg-amber-300 disabled:opacity-40"
        >
          {passwordBusy ? 'Updating...' : 'Update Password'}
        </button>
      </div>
    </form>
  </section>

  <!-- Config Backup & Restore (JSON) -->
  <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 text-xs">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h2 class="text-base font-semibold">Configuration Backup & Restore</h2>
        <p class="text-xs text-slate-400">
          Export all zones, programs, weather, MQTT, sensor, and TLS settings to a portable JSON file (admin credentials are never exported). Restoring stops any running valves and applies everything live.
        </p>
        {#if backupNotice}
          <p class="mt-2 inline-block rounded bg-emerald-500/15 px-2.5 py-1 text-[11px] text-emerald-300">
            {backupNotice}
          </p>
        {/if}
      </div>
      <div class="flex flex-wrap items-center gap-2.5">
        <a
          href="/api/config/backup"
          download="sprinklrs-backup.json"
          class="rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 font-semibold text-sky-300 hover:bg-slate-700"
        >
          Download Backup (.json)
        </a>
        <label
          class="cursor-pointer rounded-lg bg-emerald-500 px-3.5 py-2 font-semibold text-slate-950 hover:bg-emerald-400 {backupBusy
            ? 'pointer-events-none opacity-50'
            : ''}"
        >
          {backupBusy ? 'Restoring...' : 'Restore from Backup (.json)'}
          <input
            type="file"
            accept=".json,application/json"
            onchange={onRestoreBackupFile}
            class="hidden"
          />
        </label>
      </div>
    </div>
  </section>
</div>
