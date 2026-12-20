/// <reference types="node" />
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { loadCore } from './core';

await loadCore({ module_or_path: await readFile(join(import.meta.dirname, '../wasm/editor_wasm_bg.wasm')) });
