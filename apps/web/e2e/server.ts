import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname } from 'node:path';

const BASE = new URL(process.argv[2]);
const DIST = new URL('../dist/', import.meta.url);
const CONTENT_TYPES: Record<string, string> = {
  '.css': 'text/css',
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.txt': 'text/plain',
  '.wasm': 'application/wasm',
};

createServer(async (request, response) => {
  const { pathname } = new URL(request.url ?? '/', BASE);
  if (!pathname.startsWith(BASE.pathname)) {
    response.writeHead(404).end();
    return;
  }
  const name = pathname.slice(BASE.pathname.length) || 'index.html';
  const file = await readFile(new URL(`./${name}`, DIST)).catch(() => undefined);
  response.writeHead(file ? 200 : 404, { 'content-type': CONTENT_TYPES[extname(file ? name : '404.html')] });
  response.end(file ?? (await readFile(new URL('404.html', DIST))));
}).listen(Number(BASE.port), BASE.hostname);
