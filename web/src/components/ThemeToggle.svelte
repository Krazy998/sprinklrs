<script lang="ts">
  import type { Theme } from '../lib/theme';

  interface Props {
    theme: Theme;
    onChange: (theme: Theme) => void;
  }

  let { theme, onChange }: Props = $props();
</script>

<div
  role="group"
  aria-label="Color theme"
  class="inline-flex items-center rounded-lg border border-slate-700 bg-slate-900/80 p-0.5 text-xs"
>
  <button
    type="button"
    aria-pressed={theme === 'dark'}
    onclick={() => onChange('dark')}
    title="Dark theme"
    class="inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium transition {theme === 'dark'
      ? 'bg-slate-800 text-slate-100 shadow-sm'
      : 'text-slate-400 hover:text-slate-200'}"
  >
    <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" />
    </svg>
    <span class="hidden sm:inline">Dark</span>
  </button>
  <button
    type="button"
    aria-pressed={theme === 'light'}
    onclick={() => onChange('light')}
    title="Light theme"
    class="inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium transition {theme === 'light'
      ? 'bg-slate-800 text-slate-100 shadow-sm'
      : 'text-slate-400 hover:text-slate-200'}"
  >
    <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2" />
      <path d="M12 20v2" />
      <path d="m4.93 4.93 1.41 1.41" />
      <path d="m17.66 17.66 1.41 1.41" />
      <path d="M2 12h2" />
      <path d="M20 12h2" />
      <path d="m6.34 17.66-1.41 1.41" />
      <path d="m19.07 4.93-1.41 1.41" />
    </svg>
    <span class="hidden sm:inline">Light</span>
  </button>
</div>
