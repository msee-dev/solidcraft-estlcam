#!/bin/sh
# Builds dist/estlcam-gcode-<version>.zip: tests, core module, component, package.
set -e
cd "$(dirname "$0")"
python3 gen_manifest.py
(cd plugin && cargo test --quiet && RUSTFLAGS="--remap-path-prefix=$HOME=~" cargo build --release --target wasm32-unknown-unknown)
wasm-tools component new plugin/target/wasm32-unknown-unknown/release/estlcam_gcode.wasm -o package/estlcam-gcode/plugin.wasm
mkdir -p dist
python3 - <<'PY'
import json, zipfile
version = json.load(open("package/estlcam-gcode/plugin.json", encoding="utf-8"))["version"]
name = f"dist/estlcam-gcode-{version}.zip"
with zipfile.ZipFile(name, "w", zipfile.ZIP_DEFLATED) as z:
    for f in ("plugin.json", "plugin.wasm"):
        z.write(f"package/estlcam-gcode/{f}", f"estlcam-gcode/{f}")
print(name)
PY
