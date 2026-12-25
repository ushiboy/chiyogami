import { defineConfig } from '@playwright/test';

const server = new URL('http://127.0.0.1:4173/some/path/');

export default defineConfig({
  testDir: './e2e',
  testMatch: '**/*.e2e.ts',
  use: { browserName: 'chromium', baseURL: server.href, viewport: { width: 1280, height: 800 } },
  webServer: {
    command: `pnpm preview --host ${server.hostname} --strictPort --port ${server.port} --base ${server.pathname}`,
    url: server.href,
  },
});
