# Mediciones

Generado por `node bench/measure.mjs` el 2026-12-17. Apple M4, 16 GB, Node v22.23.2, darwin arm64; carga del sistema 1.8.
Documentos inventados de una página.

## Tamaño

- **Paquete comprimido (`.tgz`): 8.56 MB.** Instalado: 14.02 MB.
- WebAssembly: 2.84 MB (7.74 MB sin comprimir).
- Modelo que detecta texto: 1.59 MB (1.78 MB sin comprimir).
- Modelo que lo reconoce: 4.10 MB (4.46 MB sin comprimir).

## Tiempo y memoria

Cada fila corre en su propio proceso, con un lector. La memoria es el máximo de todo el proceso, Node incluido.

| Escenario | Páginas | Mediana, ms | p95, ms | Primera lectura, ms | Memoria máxima, MB | Núcleos usados |
|---|---|---|---|---|---|---|
| Node solo, sin leer nada | — | — | — | — | 44 | — |
| PDF con texto | 400 | 1.2 | 1.4 | 53 | 143 | 1.42 |
| PDF con texto, forzando OCR | 40 | 2164 | 2306 | 2121 | 265 | 1.01 |
| Imagen limpia A4 a 150 ppp (PNG) | 40 | 2205 | 2305 | 2125 | 252 | 1.00 |
| Escaneo malo (JPEG) | 40 | 1958 | 2159 | 1886 | 257 | 1.00 |
| Foto de 24 megapíxeles (JPEG) | 10 | 2550 | 2561 | 2800 | 329 | 1.01 |
| 200 páginas con OCR seguidas | 200 | 2525 | 2746 | 2343 | 252 | 1.00 |

La primera lectura incluye arrancar el hilo y cargar los modelos.
