import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  // GitHub Pages serves this project site from a sub-path whose casing follows
  // the repo name; a relative base keeps asset URLs correct whatever it is.
  base: process.env.GITHUB_PAGES ? './' : '/',
  plugins: [react(), tailwindcss()],
  server: {
    port: 4086,
    strictPort: false,
  },
});
