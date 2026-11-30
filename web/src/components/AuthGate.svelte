<script lang="ts">
  import { apiFetch } from '../lib/api';
  import type { Theme } from '../lib/theme';
  import type { AuthStatus } from '../lib/types';
  import ThemeToggle from './ThemeToggle.svelte';

  interface Props {
    setupRequired: boolean;
    onAuthenticated: (status: AuthStatus) => void;
    theme: Theme;
    onThemeChange: (theme: Theme) => void;
  }

  let { setupRequired, onAuthenticated, theme, onThemeChange }: Props = $props();

  let username = $state('admin');
  let password = $state('');
  let confirmPassword = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    if (setupRequired && password !== confirmPassword) {
      error = 'Passwords do not match';
      return;
    }
    busy = true;
    try {
      const endpoint = setupRequired ? '/api/auth/setup' : '/api/auth/login';
      const status = await apiFetch<AuthStatus>(endpoint, {
        method: 'POST',
        body: JSON.stringify({ username, password }),
      });
      onAuthenticated(status);
    } catch (err) {
      error = err instanceof Error ? err.message : 'Authentication failed';
    } finally {
      busy = false;
    }
  }
</script>

<div class="relative flex min-h-screen items-center justify-center px-4">
  <div class="absolute top-4 right-4">
    <ThemeToggle {theme} onChange={onThemeChange} />
  </div>
  <form
    onsubmit={submit}
    class="w-full max-w-md rounded-2xl border border-slate-800 bg-slate-900/80 p-8 shadow-2xl"
  >
    <div class="mb-6">
      <h1 class="text-2xl font-bold tracking-tight text-emerald-400">sprinklrs</h1>
      <p class="mt-1 text-sm text-slate-400">
        {setupRequired
          ? 'Create your administrator account (Argon2id secured)'
          : 'Sign in to manage your irrigation controller'}
      </p>
    </div>

    {#if error}
      <div class="mb-4 rounded-lg border border-rose-500/40 bg-rose-950/50 px-3 py-2 text-sm text-rose-200">
        {error}
      </div>
    {/if}

    <div class="space-y-4">
      <label class="block">
        <span class="text-xs font-medium uppercase tracking-wider text-slate-400">Username</span>
        <input
          type="text"
          bind:value={username}
          required
          minlength={2}
          autocomplete="username"
          class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-emerald-500 focus:outline-none"
        />
      </label>

      <label class="block">
        <span class="text-xs font-medium uppercase tracking-wider text-slate-400">Password</span>
        <input
          type="password"
          bind:value={password}
          required
          minlength={setupRequired ? 8 : 1}
          autocomplete={setupRequired ? 'new-password' : 'current-password'}
          class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-emerald-500 focus:outline-none"
        />
      </label>

      {#if setupRequired}
        <label class="block">
          <span class="text-xs font-medium uppercase tracking-wider text-slate-400">Confirm Password</span>
          <input
            type="password"
            bind:value={confirmPassword}
            required
            minlength={8}
            autocomplete="new-password"
            class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-emerald-500 focus:outline-none"
          />
        </label>
      {/if}

      <button
        type="submit"
        disabled={busy}
        class="w-full rounded-lg bg-emerald-500 px-4 py-2.5 text-sm font-semibold text-slate-950 transition hover:bg-emerald-400 disabled:opacity-50"
      >
        {busy ? 'Please wait...' : setupRequired ? 'Create Admin Account' : 'Sign In'}
      </button>
    </div>
  </form>
</div>
