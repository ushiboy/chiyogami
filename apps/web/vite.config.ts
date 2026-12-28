import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  build: { rolldownOptions: { input: ['index.html', '404.html'] } },
  plugins: [react(), tailwindcss()],
  test: {
    setupFiles: ['./src/editor/loadCoreForTests.ts'],
  },
});
