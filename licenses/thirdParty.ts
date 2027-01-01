import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';

const LICENSE_FILE = /^(licen[cs]e|unlicense|copying)/i;
const ATTRIBUTION_FILE = /^(copyright|notice)/i;
const SEPARATOR = '='.repeat(80);

const DISTRIBUTIONS = {
  web: (target = 'wasm32-unknown-unknown') => [
    rustStandardLibrary(),
    ...crates(target, ['editor-wasm']),
    ...npmPackages(),
    copied('Lucide icons, from react-icons', 'ISC AND MIT', 'lucide.txt'),
    copied('Single Page Apps for GitHub Pages', 'MIT', 'spa-github-pages.txt'),
  ],
  binaries: (target = 'x86_64-unknown-linux-musl') => [
    rustStandardLibrary(),
    ...crates(target, ['editor-cli', 'editor-mcp']),
    copied('musl libc', 'MIT', 'musl.txt'),
  ],
};

type Distribution = keyof typeof DISTRIBUTIONS;
type Software = { name: string; license: string; texts: string[] };
type CargoPackage = { name: string; version: string; license: string; source: string | null; manifest_path: string };
type NpmPackage = { name: string; versions: string[]; license: string; paths: string[] };

export function thirdPartyLicenses(distribution: Distribution, target?: string): string {
  const namesOf = new Map<string, string[]>();
  for (const { name, license, texts } of DISTRIBUTIONS[distribution](target)) {
    if (texts.length === 0) throw new Error(`${name} has no license text`);
    for (const text of texts) namesOf.set(text, [...(namesOf.get(text) ?? []), `${name} (${license})`]);
  }
  const sections = [...namesOf].map(([text, names]) => `${SEPARATOR}\n${names.join('\n')}\n${SEPARATOR}\n\n${text}\n`);
  return `chiyogami includes the third-party software below, each under the license that follows its name.\n\n${sections.join('\n')}`;
}

function rustStandardLibrary(): Software {
  const sysroot = run('rustc', ['--print', 'sysroot']).trim();
  const text = readText(join(sysroot, 'share/doc/rust/licenses/Apache-2.0.txt'));
  return { name: 'The Rust Standard Library', license: 'MIT OR Apache-2.0', texts: [text] };
}

function crates(target: string, roots: string[]): Software[] {
  const tree = run('cargo', [
    'tree',
    '--color=never',
    '--locked',
    `--target=${target}`,
    '--edges=normal,no-proc-macro',
    '--prefix=none',
    '--format={p}',
    ...roots.flatMap((root) => ['--package', root]),
  ]);
  const { packages } = JSON.parse(run('cargo', ['metadata', '--locked', '--format-version', '1'])) as {
    packages: CargoPackage[];
  };
  const packageOf = new Map(packages.map((found) => [`${found.name} v${found.version}`, found]));
  const linked = tree
    .split('\n')
    .filter(Boolean)
    .map((line) => line.split(' ', 2).join(' '));
  return [...new Set(linked)]
    .toSorted()
    .map((id) => {
      const found = packageOf.get(id);
      if (!found) throw new Error(`cargo metadata does not list ${id}`);
      return found;
    })
    .filter(({ source }) => source)
    .map(({ name, version, license, manifest_path }) => ({
      name: `${name} ${version}`,
      license,
      texts: licenseTexts(dirname(manifest_path)),
    }));
}

function npmPackages(): Software[] {
  const byLicense = JSON.parse(run('pnpm', ['--filter', 'web', 'licenses', 'list', '--prod', '--json'])) as Record<
    string,
    NpmPackage[]
  >;
  return Object.values(byLicense)
    .flat()
    .map(({ name, versions, license, paths }) => ({
      name: `${name} ${versions.join(', ')}`,
      license,
      texts: paths.flatMap(licenseTexts),
    }));
}

function copied(name: string, license: string, file: string): Software {
  return { name, license, texts: [readText(new URL(file, import.meta.url))] };
}

function licenseTexts(directory: string): string[] {
  const files = readdirSync(directory, { withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => entry.name);
  const licenses = files.filter((file) => LICENSE_FILE.test(file));
  if (licenses.length === 0) throw new Error(`${directory} has no license file`);
  return [...licenses, ...files.filter((file) => ATTRIBUTION_FILE.test(file))].map((file) =>
    readText(join(directory, file)),
  );
}

function readText(file: string | URL): string {
  const text = readFileSync(file, 'utf8').replaceAll('\r\n', '\n').trim();
  if (!text) throw new Error(`${file} is empty`);
  return text;
}

function run(command: string, args: string[]): string {
  return execFileSync(command, args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
}

if (import.meta.main) process.stdout.write(thirdPartyLicenses(process.argv[2] as Distribution, process.argv[3]));
