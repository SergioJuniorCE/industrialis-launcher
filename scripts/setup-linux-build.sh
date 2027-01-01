#!/bin/sh
# BloodUI draws through wgpu-native on Linux, which distributions don't package.
# Installs it in /usr/local, where Blood looks for it. Needs root.
# Without it the build succeeds and the launcher can't open a window.
set -eu
folder=$(mktemp -d)
trap 'rm -rf -- "$folder"' EXIT
curl --fail --location --silent --show-error --retry 3 --output "$folder/wgpu.zip" \
  https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-x86_64-release.zip
echo "95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a  $folder/wgpu.zip" | sha256sum --check --quiet
unzip -q "$folder/wgpu.zip" -d "$folder"
mkdir -p /usr/local/include/webgpu /usr/local/lib
cp "$folder"/include/webgpu/*.h /usr/local/include/webgpu/
# Only the static library, so it ends up in the launcher.
cp "$folder/lib/libwgpu_native.a" /usr/local/lib/
