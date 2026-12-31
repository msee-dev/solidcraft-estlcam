#!/bin/sh
# Builds dist/estlcam-cam-<version>.zip: tests, core module, component, package.
set -e
cd "$(dirname "$0")"
python3 designs/icons.py
python3 gen_manifest.py
(cd plugin && cargo test --quiet && RUSTFLAGS="--remap-path-prefix=$HOME=~" cargo build --release --target wasm32-unknown-unknown)
wasm-tools component new plugin/target/wasm32-unknown-unknown/release/estlcam_cam.wasm -o package/estlcam-cam/plugin.wasm
mkdir -p dist
python3 - <<'PY'
import json, pathlib, zipfile
version = json.load(open("package/estlcam-cam/plugin.json", encoding="utf-8"))["version"]
name = f"dist/estlcam-cam-{version}.zip"
with zipfile.ZipFile(name, "w", zipfile.ZIP_DEFLATED) as z:
    package = pathlib.Path("package/estlcam-cam")
    for f in [package / "plugin.json", package / "plugin.wasm", *sorted(package.glob("icons/*.svg"))]:
        z.write(f, f.relative_to("package"))
print(name)
PY
