#!/bin/bash
# Builds Orvyn Bar for Intel and Apple Silicon as one app, and packs it into target/mac. Runs on a Mac.
set -euo pipefail
cd "$(dirname "$0")/../.."

export MACOSX_DEPLOYMENT_TARGET=11.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
both=(aarch64-apple-darwin x86_64-apple-darwin)
rustup target add "${both[@]}"
for target in "${both[@]}"; do
    cargo build --locked --release --target "$target"
done

out=target/mac
app="$out/Orvyn Bar.app"
rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/orvyn-bar" target/{aarch64,x86_64}-apple-darwin/release/orvyn-bar
sed "s/VERSION/$version/" packaging/mac/Info.plist > "$app/Contents/Info.plist"
cp packaging/mac/icon.icns "$app/Contents/Resources/icon.icns"
plutil -lint "$app/Contents/Info.plist"

# Signed without a certificate. Apple Silicon runs nothing that has no signature at all.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "$out/Orvyn-Bar-macOS.zip"
lipo -archs "$app/Contents/MacOS/orvyn-bar"
ls -l "$out"
