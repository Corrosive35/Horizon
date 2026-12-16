import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  // URL relatives : le serveur réécrit <base> selon HORIZON_BASE_PATH.
  base: './',
  build: { target: 'es2022', assetsInlineLimit: 0 },
  server: {
    proxy: { '/api': 'http://127.0.0.1:7480' },
  },
});
