// @vitest-environment jsdom
import { locks } from 'node:worker_threads';

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { TabLocks } from './tabLocks';

const NOTHING_KEPT = new Set<string>();

const tabs: TabLocks[] = [];

beforeEach(() => {
  Object.defineProperty(navigator, 'locks', { value: locks, configurable: true });
});

afterEach(async () => {
  for (const tab of tabs.splice(0)) tab.keepOnly(NOTHING_KEPT);
  await vi.waitFor(async () => expect((await locks.query()).held).toEqual([]));
  Reflect.deleteProperty(navigator, 'locks');
});

function openTab() {
  const tab = new TabLocks();
  tabs.push(tab);
  return tab;
}

async function editing(image: string) {
  const tab = openTab();
  expect(await opens(tab, image)).toBe(true);
  return tab;
}

async function opens(tab: TabLocks, image: string) {
  const onWait = vi.fn();
  const isOpen = await tab.waitForImage(image, new AbortController().signal, onWait);
  return isOpen && onWait.mock.calls.length === 0;
}

describe('REQ-011 a tab is not refused by a lock it had itself', () => {
  it('replaces the project while it keeps an image it could not save', async () => {
    const tab = await editing('hero');
    expect(await tab.tryProject()).toBe(true);
    expect(await openTab().tryImage('hero'), 'the image stays with this tab').toBe(false);
  });

  it.each([
    ['deletes the image', (tab: TabLocks) => tab.tryImage('hero')],
    ['may ask to delete the image', async (tab: TabLocks) => !(await tab.isImageElsewhere('hero'))],
    ['may ask to replace the project', async (tab: TabLocks) => !(await tab.isProjectElsewhere())],
    ['replaces the project', (tab: TabLocks) => tab.tryProject()],
    ['opens the image again without waiting', (tab: TabLocks) => opens(tab, 'hero')],
    ['opens another image without waiting', (tab: TabLocks) => opens(tab, 'tree')],
  ])('%s right after it gave the image back', async (_what, act) => {
    const tab = await editing('hero');
    tab.keepOnly(NOTHING_KEPT);
    expect(await act(tab)).toBe(true);
  });

  it('opens an image without waiting, or replaces again, right after a replacement was saved', async () => {
    const tab = openTab();
    for (const act of [() => opens(tab, 'hero'), () => tab.tryProject()]) {
      expect(await tab.tryProject()).toBe(true);
      tab.keepOnly(NOTHING_KEPT);
      expect(await act()).toBe(true);
      tab.keepOnly(NOTHING_KEPT);
    }
  });
});

it('REQ-011 a tab that begins to edit in between refuses the replacement, which keeps the image and can be made later', async () => {
  const tab = await editing('hero');
  const { promise: edits, resolve: leave } = Promise.withResolvers<void>();
  const replacing = tab.tryProject();
  const other = locks.request('chiyogami:', { mode: 'shared' }, () => edits);
  expect(await replacing).toBe(false);
  expect(await openTab().tryImage('hero')).toBe(false);
  leave();
  await other;
  expect(await openTab().tryProject(), 'this tab still edits').toBe(false);
  expect(await tab.tryProject(), 'nobody else edits any more').toBe(true);
});

it('REQ-011 a tab that waits for a replacement to end leaves the image to the tab that replaces', async () => {
  const [replacing, waiting] = [openTab(), openTab()];
  expect(await replacing.tryProject()).toBe(true);
  const onWait = vi.fn();
  const waited = waiting.waitForImage('hero', new AbortController().signal, onWait);
  await vi.waitFor(() => expect(onWait).toHaveBeenCalledOnce());
  expect(await replacing.tryImage('hero')).toBe(true);
  replacing.keepOnly(NOTHING_KEPT);
  expect(await waited).toBe(true);
});
