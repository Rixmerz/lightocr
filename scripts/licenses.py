"""Escribe THIRD_PARTY_LICENSES.md: los crates que quedan dentro de lightocr.wasm, con su licencia y
el texto de sus archivos de licencia, sacados del propio crate. python3 scripts/licenses.py"""
import json, subprocess
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--filter-platform", "wasm32-unknown-unknown", "--locked"],
    cwd=ROOT, capture_output=True, text=True, check=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
root = meta["resolve"]["root"]

# Solo dependencias normales; las macros corren al compilar y no quedan en el binario.
seen, pending = set(), [root]
while pending:
    current = pending.pop()
    if current in seen:
        continue
    seen.add(current)
    for dep in nodes[current]["deps"]:
        package = packages[dep["pkg"]]
        is_macro = any("proc-macro" in target["kind"] for target in package["targets"])
        if not is_macro and any(kind["kind"] is None for kind in dep["dep_kinds"]):
            pending.append(dep["pkg"])
seen.discard(root)

texts = defaultdict(list)  # El mismo texto lo comparten muchos crates.
rows = []
missing = []
for package in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    folder = Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")))
    if not files:
        # Un crate publicado sin su licencia: el texto se tomó de su repositorio.
        family = package["name"].split("-")[0]
        files = sorted((ROOT / "scripts" / "licenses").glob(f"{package['name']}.txt")) or sorted(
            (ROOT / "scripts" / "licenses").glob(f"{family}-LICENSE*.txt")
        )
    if not files:
        missing.append((package["name"], package.get("repository") or ""))
        continue
    names = f"{package['name']} {package['version']}"
    for file in files:
        texts[file.read_text(errors="replace").strip()].append(names)
    rows.append(f"| {package['name']} | {package['version']} | {package['license']} | {package.get('repository') or ''} |")

if missing:
    raise SystemExit("Sin archivo de licencia: " + json.dumps(missing))

parts = [
    "# Licencias de terceros\n",
    "Generado por `python3 scripts/licenses.py`. Son los crates que quedan dentro de `lightocr.wasm`, el",
    "módulo que publica el paquete de npm. Al usar el crate en un programa nativo, cargo puede agregar otros.\n",
    "Los modelos de OCR y su diccionario tienen su propia sección en `NOTICE`.\n",
    f"## Crates ({len(rows)})\n",
    "| Crate | Versión | Licencia | Repositorio |", "|---|---|---|---|", *rows, "",
    "## Textos de las licencias\n",
]
for text, owners in sorted(texts.items(), key=lambda item: item[1][0]):
    parts += [f"### {', '.join(owners)}\n", "```text", text, "```", ""]
(ROOT / "THIRD_PARTY_LICENSES.md").write_text("\n".join(parts))
print(f"{len(rows)} crates, {len(texts)} textos distintos")
