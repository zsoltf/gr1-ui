#!/usr/bin/env bash
# Reproduce the private ARM package locally; never executes the ARM engine.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p device-build/downloads
image=device-build/downloads/gr1_3part_3.0.0-b9_15jan25.img.zip
firmware=device-build/downloads/gr1_firmware_3.4.4_24117ba.tgz
if [[ ! -f "$image" ]]; then
  curl --fail --location --retry 2 -o "$image.partial" https://www.tastychips.nl/downloads/GR-1/SD/gr1_3part_3.0.0-b9_15jan25.img.zip
  mv "$image.partial" "$image"
fi
if [[ ! -f "$firmware" ]]; then
  curl --fail --location --retry 2 -o "$firmware.partial" https://www.tastychips.nl/downloads/GR-1/Firmware/gr1_firmware_3.4.4_24117ba.tgz
  mv "$firmware.partial" "$firmware"
fi
python3 -m venv device-build/tools-venv
device-build/tools-venv/bin/pip install -r tools/device/requirements.txt
device-build/tools-venv/bin/python tools/device/prepare.py --image "$image" --firmware "$firmware"
python3 tools/bootstrap.py --firmware "$firmware" --python device-build/tools-venv/bin/python
device-build/tools-venv/bin/python tools/device/generate.py "$firmware" --out device-build/generated
cmp ui/src/device/abi.rs device-build/generated/abi.rs
cmp ui/src/device/defaults.json device-build/generated/defaults.json
cargo metadata --locked --format-version 1 --manifest-path ui/Cargo.toml > device-build/cargo-metadata.json
sdl_source=$(python3 -c 'import json,pathlib; m=json.load(open("device-build/cargo-metadata.json")); print(next(str(pathlib.Path(p["manifest_path"]).parent/"SDL") for p in m["packages"] if p["name"]=="sdl2-sys"))')
docker build -t gr1-rust-build:1.90.0 -f tools/device/Dockerfile tools/device
# The public original Rings DSP is built privately beside the retained engine.
rings_source="${RINGS_SOURCE_ROOT:-$PWD/device-build/rings-source}"
python3 tools/rings/prepare.py --source-root "$rings_source"
mkdir -p device-build/package/lib
python3 tools/rings/build.py --library --cross --source-root "$rings_source" --output device-build/package/lib/libgr1-resonator.so
# Keep build output writable by the host user that packages it. Each stage
# logs to a file; a failure prints that log's end so CI shows the cause.
logged() {
  log=$1; shift
  "$@" > "$log" 2>&1 || { status=$?; echo "Failed (exit $status); last lines of $log:"; tail -n 60 "$log"; exit "$status"; }
}
logged device-build/sdl-build.log docker run --rm --user "$(id -u):$(id -g)" -e CARGO_HOME=/work/device-build/docker-cargo -v "$PWD:/work" -v "$sdl_source:/sdl:ro" gr1-rust-build:1.90.0 sh tools/device/build-sdl.sh
logged device-build/app-build.log docker run --rm --user "$(id -u):$(id -g)" -e CARGO_HOME=/work/device-build/docker-cargo -v "$PWD:/work" gr1-rust-build:1.90.0 sh tools/device/build-app.sh
device-build/tools-venv/bin/python tools/device/check-panel.py
device-build/tools-venv/bin/python tools/device/check-nes.py
device-build/tools-venv/bin/python tools/device/check-elf.py | tee device-build/elf-check.txt
device-build/tools-venv/bin/python tools/device/check-elf.py --nes-only | tee device-build/nes-elf-check.txt
device-build/tools-venv/bin/python tools/device/package.py --sdl-source "$sdl_source"
