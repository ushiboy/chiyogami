import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import type { Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

import { thirdPartyLicenses } from '../../licenses/thirdParty';

const licenses: Plugin = {
  name: 'third-party-licenses',
  generateBundle() {
    this.emitFile({ type: 'asset', fileName: 'THIRD_PARTY_LICENSES.txt', source: thirdPartyLicenses('web') });
  },
};

export default defineConfig({
  build: { rolldownOptions: { input: ['index.html', '404.html'] } },
  plugins: [react(), tailwindcss(), licenses],
  test: {
    setupFiles: ['./src/editor/loadCoreForTests.ts'],
  },
});
