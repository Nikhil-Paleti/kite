import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

export default {
  preprocess: vitePreprocess(),
  compilerOptions: {
    // Component styles go to the CSS file, never inline <style> tags,
    // which the CSP would block.
    css: 'external',
  },
};
