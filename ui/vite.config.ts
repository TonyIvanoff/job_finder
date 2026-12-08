import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

// Tauri expects a fixed dev port (devUrl in src-tauri/tauri.conf.json).
export default defineConfig({
  plugins: [svelte()],
  // Tests render components: use Svelte's browser build, not the server one.
  resolve: process.env.VITEST ? { conditions: ['browser'] } : undefined,
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    target: 'es2022',
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
    // The theme test reads app.css (contrast check).
    css: { include: [/app\.css/] },
  },
});
