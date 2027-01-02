#!/bin/sh
# Wrap a bundled NeoV8.clap into NeoV8.component (AUv2, macOS).
# usage: tools/au/build-au.sh <NeoV8.clap> <output dir>   ->  <output dir>/NeoV8.component
set -e
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
CLAP="$(cd "$1" && pwd)"
OUT=$2
VERSION=$(node -p "require('$ROOT/package.json').version")
BUILD="$ROOT/engine/target/au"
# CMake writes the Info.plist's AudioComponents and embeds the .clap only when it links the wrapper: a rebuild that
# finds it up to date would leave a component the system does not list, with the old .clap in it. So always relink.
[ ! -d "$BUILD" ] || find "$BUILD" -name NeoV8.component -type d -prune -exec rm -rf {} +
# same architectures as the .clap (universal in CI)
ARCHS=$(lipo -archs "$CLAP/Contents/MacOS/NeoV8" | tr ' ' ';')
cmake -S "$ROOT/tools/au" -B "$BUILD" -DCMAKE_BUILD_TYPE=Release -DNEOV8_VERSION="$VERSION" \
    -DNEOV8_CLAP="$CLAP" -DCMAKE_OSX_ARCHITECTURES="$ARCHS" >&2
cmake --build "$BUILD" --target neov8_auv2 --parallel >&2
AU=$(find "$BUILD" -name NeoV8.component -type d | head -1)
mkdir -p "$OUT"
rm -rf "$OUT/NeoV8.component"
cp -R "$AU" "$OUT/NeoV8.component"
codesign --force --deep -s - "$OUT/NeoV8.component"
echo "$OUT/NeoV8.component"
