/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// The built app ends up inside the kite binary (see src/web.rs), which
// serves it with a strict Content-Security-Policy: no inline scripts or
// styles, nothing from other origins but pictures. Keep the build inside
// those lines.
export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  resolve: mode === 'test' ? { conditions: ['browser'] } : undefined,
  test: {
    include: ['src/**/*.test.ts'],
    environment: 'node',
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: 'es2022',
    // Vite's preload polyfill and inlined data: URLs would both break the CSP.
    modulePreload: { polyfill: false },
    assetsInlineLimit: 0,
  },
  server: {
    // `cargo run -- --dev me` in the repo root, then `npm run dev` here.
    proxy: { '/api': 'http://127.0.0.1:7879' },
  },
}));
