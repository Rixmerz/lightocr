// Writes bench/results.md: package size, peak memory and time per page.
// Needs `pnpm build` in npm/ and the documents of bench/gen.py in bench/docs.
//   node bench/measure.mjs
import { execFileSync } from 'node:child_process';
import { readFileSync, statSync, writeFileSync } from 'node:fs';
import { cpus, loadavg, totalmem } from 'node:os';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const at = (path) => fileURLToPath(new URL(path, import.meta.url));
const MB = 1e6;
const quantile = (sorted, q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];

const docs = (suffix) => [0, 1, 2, 3].map((k) => `docs/d${k}${suffix}`);
const SCENARIOS = {
  'Node solo, sin leer nada': { files: [], rounds: 0 },
  'PDF con texto': { files: docs('.pdf'), rounds: 100 },
  'PDF con texto, forzando OCR': { files: docs('.pdf'), rounds: 10, mode: 'ocr' },
  'Imagen limpia A4 a 150 ppp (PNG)': { files: docs('_limpio.png'), rounds: 10 },
  'Escaneo malo (JPEG)': { files: docs('_malo.jpg'), rounds: 10 },
  'Foto de 24 megapíxeles (JPEG)': { files: ['docs/foto24.jpg'], rounds: 10 },
  '200 páginas con OCR seguidas': { files: docs('_limpio.png'), rounds: 50 },
};

if (process.argv[2]) {
  const { files, rounds, mode } = SCENARIOS[process.argv[2]];
  const times = [];
  let first = 0;
  if (files.length) {
    const { createReader } = await import('../npm/dist/index.js');
    const reader = createReader();
    const bytes = files.map((file) => readFileSync(at(file)));
    const read = async (data) => {
      const started = performance.now();
      await reader.read(data, { mode, pages: [1] });
      return performance.now() - started;
    };
    first = await read(bytes[0]);
    for (let round = 0; round < rounds; round += 1) for (const data of bytes) times.push(await read(data));
    await reader.close();
  }
  const { maxRSS, userCPUTime, systemCPUTime } = process.resourceUsage();
  const cores = (userCPUTime + systemCPUTime) / 1000 / (performance.now() || 1);
  console.log(JSON.stringify({ first, times, peak: maxRSS * 1024, cores }));
} else {
  const rows = Object.keys(SCENARIOS).map((name) => {
    const output = execFileSync(process.execPath, [fileURLToPath(import.meta.url), name], { encoding: 'utf8' });
    const { first, times, peak, cores } = JSON.parse(output);
    times.sort((a, b) => a - b);
    const ms = (value) => (value < 10 ? value.toFixed(1) : value.toFixed(0));
    const cells = times.length
      ? [times.length, ms(quantile(times, 0.5)), ms(quantile(times, 0.95)), ms(first), (peak / MB).toFixed(0), cores.toFixed(2)]
      : ['—', '—', '—', '—', (peak / MB).toFixed(0), '—'];
    return `| ${[name, ...cells].join(' | ')} |`;
  });
  const [{ size, unpackedSize }] = JSON.parse(
    execFileSync('npm', ['pack', '--dry-run', '--json'], { cwd: at('../npm'), encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }),
  );
  const part = (path) => `${(gzipSync(readFileSync(at(path)), { level: 9 }).length / MB).toFixed(2)} MB (${(statSync(at(path)).size / MB).toFixed(2)} MB sin comprimir)`;
  const report = `# Mediciones

Generado por \`node bench/measure.mjs\` el ${new Date().toISOString().slice(0, 10)}. ${cpus()[0].model}, ${(totalmem() / 2 ** 30).toFixed(0)} GB, Node ${process.version}, ${process.platform} ${process.arch}; carga del sistema ${loadavg()[0].toFixed(1)}.
Documentos inventados de una página.

## Tamaño

- **Paquete comprimido (\`.tgz\`): ${(size / MB).toFixed(2)} MB.** Instalado: ${(unpackedSize / MB).toFixed(2)} MB.
- WebAssembly: ${part('../npm/dist/lightocr.wasm')}.
- Modelo que detecta texto: ${part('../models/pp-ocrv6_tiny_det.onnx')}.
- Modelo que lo reconoce: ${part('../models/pp-ocrv6_tiny_rec.onnx')}.

## Tiempo y memoria

Cada fila corre en su propio proceso, con un lector. La memoria es el máximo de todo el proceso, Node incluido.

| Escenario | Páginas | Mediana, ms | p95, ms | Primera lectura, ms | Memoria máxima, MB | Núcleos usados |
|---|---|---|---|---|---|---|
${rows.join('\n')}

La primera lectura incluye arrancar el hilo y cargar los modelos.
`;
  writeFileSync(at('results.md'), report);
  console.log(report);
}
