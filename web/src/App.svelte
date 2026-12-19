<script lang="ts">
  import { onMount } from 'svelte';
  import { apiFetch, connectStatusSocket } from './lib/api';
  import { applyTheme, getStoredTheme, type Theme } from './lib/theme';
  import type {
    AnalyticsSummary,
    AuthStatus,
    ControllerSnapshot,
    DayPreview,
    EventLogEntry,
    Program,
    SystemInfoResponse,
    SystemSettings,
    UpdaterStatus,
    ZoneConfig,
  } from './lib/types';
  import AuthGate from './components/AuthGate.svelte';
  import DashboardTab from './components/DashboardTab.svelte';
  import ProgramsTab from './components/ProgramsTab.svelte';
  import PreviewTab from './components/PreviewTab.svelte';
  import AnalyticsTab from './components/AnalyticsTab.svelte';
  import SettingsTab from './components/SettingsTab.svelte';
  import SystemTab from './components/SystemTab.svelte';
  import ThemeToggle from './components/ThemeToggle.svelte';

  type Tab = 'dashboard' | 'programs' | 'preview' | 'analytics' | 'settings' | 'system';

  let theme = $state<Theme>(getStoredTheme());
  let auth = $state<AuthStatus | null>(null);
  let activeTab = $state<Tab>('dashboard');
  let wsConnected = $state(false);

  function setTheme(next: Theme) {
    theme = next;
    applyTheme(next);
  }

  let snapshot = $state<ControllerSnapshot | null>(null);
  let zones = $state<ZoneConfig[]>([]);
  let programs = $state<Program[]>([]);
  let preview = $state<DayPreview[]>([]);
  let analytics = $state<AnalyticsSummary | null>(null);
  let analyticsDays = $state(14);
  let settings = $state<SystemSettings | null>(null);
  let systemInfo = $state<SystemInfoResponse | null>(null);
  let events = $state<EventLogEntry[]>([]);
  let updater = $state<UpdaterStatus | null>(null);

  let disconnectWs: (() => void) | null = null;

  async function loadAllData() {
    const [s, z, p, pr, an, cfg, sys, ev, up] = await Promise.all([
      apiFetch<ControllerSnapshot>('/api/status'),
      apiFetch<ZoneConfig[]>('/api/zones'),
      apiFetch<Program[]>('/api/programs'),
      apiFetch<DayPreview[]>('/api/schedule/preview'),
      apiFetch<AnalyticsSummary>(`/api/analytics?days=${analyticsDays}`),
      apiFetch<SystemSettings>('/api/settings'),
      apiFetch<SystemInfoResponse>('/api/system'),
      apiFetch<EventLogEntry[]>('/api/events?limit=150'),
      apiFetch<UpdaterStatus>('/api/updater'),
    ]);
    snapshot = s;
    zones = z;
    programs = p;
    preview = pr;
    analytics = an;
    settings = cfg;
    systemInfo = sys;
    events = ev;
    updater = up;
  }

  async function refreshSystemInfo() {
    const [sys, ev, up] = await Promise.all([
      apiFetch<SystemInfoResponse>('/api/system'),
      apiFetch<EventLogEntry[]>('/api/events?limit=150'),
      apiFetch<UpdaterStatus>('/api/updater'),
    ]);
    systemInfo = sys;
    events = ev;
    updater = up;
  }

  function startRealtime() {
    disconnectWs?.();
    disconnectWs = connectStatusSocket(
      (snap) => {
        snapshot = snap;
      },
      (connected) => {
        wsConnected = connected;
      }
    );
  }

  async function onAuthenticated(status: AuthStatus) {
    auth = status;
    await loadAllData();
    startRealtime();
  }

  async function logout() {
    disconnectWs?.();
    await apiFetch('/api/auth/logout', { method: 'POST' });
    auth = await apiFetch<AuthStatus>('/api/auth/status');
  }

  async function emergencyStop() {
    snapshot = await apiFetch<ControllerSnapshot>('/api/queue/emergency-stop', { method: 'POST' });
  }

  async function changeAnalyticsDays(d: number) {
    analyticsDays = d;
    analytics = await apiFetch<AnalyticsSummary>(`/api/analytics?days=${d}`);
  }

  function selectTab(id: Tab) {
    activeTab = id;
    if (id === 'system') {
      refreshSystemInfo();
    } else if (id === 'analytics') {
      changeAnalyticsDays(analyticsDays);
    }
  }

  onMount(() => {
    applyTheme(theme);
    if ('serviceWorker' in navigator) {
      navigator.serviceWorker.register('/sw.js').catch(() => {});
    }
    apiFetch<AuthStatus>('/api/auth/status').then(async (status) => {
      auth = status;
      if (status.authenticated) {
        await loadAllData();
        startRealtime();
      }
    });
    return () => disconnectWs?.();
  });
</script>

{#if !auth}
  <div class="flex min-h-screen items-center justify-center text-sm text-slate-400">
    Connecting to sprinklrs...
  </div>
{:else if !auth.authenticated}
  <AuthGate setupRequired={auth.setup_required} {onAuthenticated} {theme} onThemeChange={setTheme} />
{:else}
  <div class="mx-auto max-w-7xl px-4 py-6">
    <header class="mb-6 flex flex-wrap items-center justify-between gap-4 border-b border-slate-800 pb-4">
      <div class="flex items-center gap-3">
        <div>
          <h1 class="text-xl font-bold tracking-tight text-emerald-400">sprinklrs</h1>
          <p class="text-xs text-slate-400">
            v{snapshot?.version ?? '0.1.0'} · Signed in as {auth.username}
          </p>
        </div>
        <span
          class="rounded-full px-2.5 py-0.5 text-[11px] font-medium {wsConnected
            ? 'bg-emerald-500/15 text-emerald-300'
            : 'bg-slate-800 text-slate-400'}"
        >
          {wsConnected ? 'Live WS' : 'Reconnecting'}
        </span>
        {#if snapshot?.dry_run}
          <span class="rounded-full bg-amber-500/20 px-2.5 py-0.5 text-[11px] font-medium text-amber-300">
            Dry-Run
          </span>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <ThemeToggle {theme} onChange={setTheme} />
        <button
          onclick={emergencyStop}
          class="rounded-lg bg-rose-600 px-3.5 py-1.5 text-xs font-bold tracking-wide text-white shadow hover:bg-rose-500"
        >
          EMERGENCY ALL-OFF
        </button>
        <button
          onclick={logout}
          class="rounded-lg border border-slate-700 px-3 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
        >
          Logout
        </button>
      </div>
    </header>

    <nav class="mb-6 flex flex-wrap gap-1.5">
      {#each [
        ['dashboard', 'Dashboard'],
        ['programs', 'Programs'],
        ['preview', '7-Day Preview'],
        ['analytics', 'Analytics'],
        ['settings', 'Settings'],
        ['system', 'System'],
      ] as [id, label]}
        <button
          onclick={() => selectTab(id as Tab)}
          class="inline-flex items-center gap-1.5 rounded-lg px-3.5 py-2 text-xs font-semibold transition {activeTab === id
            ? 'bg-emerald-500 text-slate-950'
            : 'border border-slate-800 bg-slate-900/70 text-slate-300 hover:border-slate-700'}"
        >
          {label}
          {#if id === 'system' && updater?.state.state === 'available'}
            <span
              class="inline-block h-2 w-2 rounded-full {activeTab === id ? 'bg-slate-950' : 'bg-emerald-400'}"
              title="Software update available"
            ></span>
          {/if}
        </button>
      {/each}
    </nav>

    {#if activeTab === 'dashboard' && snapshot}
      <DashboardTab {snapshot} {zones} onRefresh={loadAllData} />
    {:else if activeTab === 'programs'}
      <ProgramsTab {programs} {zones} onRefresh={loadAllData} />
    {:else if activeTab === 'preview'}
      <PreviewTab {preview} onRefresh={loadAllData} />
    {:else if activeTab === 'analytics'}
      <AnalyticsTab
        {analytics}
        days={analyticsDays}
        {settings}
        onChangeDays={changeAnalyticsDays}
        onRefresh={loadAllData}
      />
    {:else if activeTab === 'settings' && settings}
      <SettingsTab {zones} {settings} {systemInfo} onRefresh={loadAllData} />
    {:else if activeTab === 'system'}
      <SystemTab {snapshot} {systemInfo} {events} {updater} onRefresh={refreshSystemInfo} />
    {/if}
  </div>
{/if}
