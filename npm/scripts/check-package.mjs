// Packs dist/, installs the .tgz in empty TypeScript projects and runs it there.
// Run `pnpm build` first.
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('..', import.meta.url));
const root = realpathSync(mkdtempSync(join(tmpdir(), 'lightocr-package-')));
// Only Node and the system's basic tools: no cargo, no node_modules/.bin of this project.
const env = { HOME: process.env.HOME, PATH: `${dirname(process.execPath)}:/usr/bin:/bin` };
const run = (cwd, command, ...args) => execFileSync(command, args, { cwd, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });

const PROGRAM = `
import { readFileSync } from 'node:fs';
import { createReader, ReadError, type Page, type Span } from 'lightocr';

async function main(): Promise<void> {
  const reader = createReader();
  for (const name of ['text.pdf', 'scan.pdf', 'mixed.pdf', 'page.png']) {
    const { pages } = await reader.read(readFileSync(name), { pages: [1], mode: 'auto', timeoutMs: 60_000 });
    const page: Page = pages[0]!;
    const span: Span | undefined = page.lines.flat().find(({ text }) => text === '$1.063.424');
    if (!span || !page.text.includes('06/11/2028')) throw new Error(name + ' was read wrong: ' + page.text);
    const [x0, y0]: [number, number, number, number] = span.bbox;
    console.log('  ' + name, page.source, span.text, Math.round(x0), Math.round(y0), span.confidence);
  }
  try {
    await reader.read(new Uint8Array());
    throw new Error('it should fail');
  } catch (error) {
    if (!(error instanceof ReadError) || error.code !== 'UNSUPPORTED_FORMAT') throw error;
  }
  await reader.close();
}
void main();
`;

try {
  const [packed] = Object.values(JSON.parse(run(here, 'npm', 'pack', '--json', '--pack-destination', root)));
  const tgz = join(root, packed.filename);
  const files = packed.files.map((file) => file.path);
  console.log(`${packed.filename}: ${(packed.size / 1e6).toFixed(2)} MB, ${(packed.unpackedSize / 1e6).toFixed(2)} MB installed`);
  console.log(files.map((file) => `  ${file}`).join('\n'));

  const native = files.filter((file) => /\.(node|so|dylib|dll|exe|gyp|rs)$/.test(file));
  if (native.length) throw new Error(`native or source files: ${native}`);

  for (const [name, type, typescript] of [
    ['esm', 'module', '7'],
    ['commonjs', 'commonjs', '7'],
    ['esm-ts5', 'module', '5'],
  ]) {
    const project = join(root, name);
    mkdirSync(project);
    writeFileSync(join(project, 'package.json'), JSON.stringify({ name, private: true, type }));
    writeFileSync(join(project, 'main.ts'), PROGRAM);
    for (const file of ['text.pdf', 'scan.pdf', 'mixed.pdf', 'page.png']) {
      cpSync(join(here, '../tests/fixtures', file), join(project, file));
    }
    run(project, 'npm', 'install', '--no-audit', '--no-fund', tgz);
    const installed = readdirSync(join(project, 'node_modules')).filter((entry) => !entry.startsWith('.'));
    if (installed.join() !== 'lightocr') throw new Error(`it brought more packages: ${installed}`);
    const { scripts = {} } = JSON.parse(readFileSync(join(project, 'node_modules/lightocr/package.json'), 'utf8'));
    const hooks = Object.keys(scripts).filter((script) => /^(pre|post)?install$|^prepare$/.test(script));
    if (hooks.length) throw new Error(`it runs scripts when installed: ${hooks}`);

    run(project, 'npm', 'install', '--no-audit', '--no-fund', '-D', `typescript@${typescript}`, '@types/node@22');
    const version = run(project, 'node_modules/.bin/tsc', '--version').trim();
    console.log(`${name}: TypeScript ${version}`);
    run(project, 'node_modules/.bin/tsc', '--strict', '--module', 'nodenext', '--target', 'es2023', '--types', 'node', 'main.ts');
    process.stdout.write(run(project, process.execPath, 'main.js'));
  }
  console.log('The package works.');
} finally {
  rmSync(root, { recursive: true, force: true });
}
