import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  base: './',
  plugins: [react()],
  test: {
    setupFiles: ['./src/editor/loadCoreForTests.ts'],
  },
});
