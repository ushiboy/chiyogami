// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from './App';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('App', () => {
  it('offers the connection to chiyogami-mcp only once the wasm core is ready', async () => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    render(<App />);

    expect(screen.queryByRole('textbox', { name: 'Connection code' })).toBeNull();
    expect(await screen.findByRole('textbox', { name: 'Connection code' })).toBeDefined();
  });
});
