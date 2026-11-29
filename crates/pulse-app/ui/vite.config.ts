/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';

// Two pages: the main window and the tray flyout. In `mock` mode the bridge is a recorded replay used by the
// Playwright suite; the production bundle never contains it.
export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  base: './',
  resolve: {
    alias: {
      $bridge: fileURLToPath(
        new URL(mode === 'mock' ? './src/lib/mock/bridge-mock.ts' : './src/lib/bridge-tauri.ts', import.meta.url),
      ),
    },
  },
  build: {
    target: 'es2022',
    // Keep every asset as a file: inline data URLs would need a looser CSP.
    assetsInlineLimit: 0,
    sourcemap: false,
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL('./index.html', import.meta.url)),
        flyout: fileURLToPath(new URL('./flyout.html', import.meta.url)),
      },
    },
  },
  test: {
    include: ['tests/unit/**/*.test.ts'],
    environment: 'node',
  },
}));
