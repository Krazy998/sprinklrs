import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';

const distDir = fileURLToPath(new URL('./dist', import.meta.url));

export default defineConfig({
  plugins: [
    svelte(),
    tailwindcss(),
    {
      name: 'preserve-dist-gitkeep',
      closeBundle() {
        fs.mkdirSync(distDir, { recursive: true });
        fs.writeFileSync(path.join(distDir, '.gitkeep'), '');
      },
    },
  ],
  server: {
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:8080',
        changeOrigin: true,
        ws: true,
      },
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
});
