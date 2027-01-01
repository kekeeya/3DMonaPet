#!/bin/zsh
# Builds MonaPet.app and, in a disk image, what is handed out:
# target/package/MonaPet_<version>_<processor>.dmg
set -e
cd "${0:A:h}/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case $(uname -m) in arm64) processor=aarch64 ;; *) processor=x64 ;; esac

# The least macOS it is for; and no path of this computer's in what is handed out.
export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS="-C strip=symbols --remap-path-prefix=$HOME=. --remap-path-prefix=${PWD:h}=."
cargo build --release --bin MonaPet

out=target/package
app=$out/image/MonaPet.app
rm -rf $out
mkdir -p $app/Contents/MacOS $app/Contents/Resources
cp target/release/MonaPet $app/Contents/MacOS/monapet
cp ../app/src-tauri/icons/icon.icns $app/Contents/Resources/
sed "s/VERSION/$version/" macos/Info.plist > $app/Contents/Info.plist
codesign --force --sign - --options runtime $app
codesign --verify --strict $app

ln -s /Applications $out/image/Applications
hdiutil create -quiet -volname MonaPet -srcfolder $out/image -format UDZO -ov $out/MonaPet_${version}_$processor.dmg
echo "$PWD/$out/MonaPet_${version}_$processor.dmg"
