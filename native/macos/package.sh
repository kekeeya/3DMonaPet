#!/bin/zsh
# Builds MonaPet.app and, in a disk image, what is handed out:
# target/package/MonaPet_<version>_universal.dmg, for Intel and Apple silicon alike.
set -e
cd "${0:A:h}/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# The least macOS it is for; and no path of this computer's in what is handed out.
export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS="-C strip=symbols --remap-path-prefix=$HOME=. --remap-path-prefix=${PWD:h}=."

# aubio comes with its interface written out for Intel Macs only. It is the same to the
# letter on Apple silicon: a copy of it is given that too.
aubio=target/aubio-sys
rm -rf $aubio
cp -R ${CARGO_HOME:-$HOME/.cargo}/registry/src/*/aubio-sys-0.2.1 $aubio
cp $aubio/src/bindings/{x86_64,aarch64}-macos-_single.rs
cp Cargo.lock target/Cargo.lock

built=()
for processor in aarch64 x86_64; do
    target=$processor-apple-darwin
    with=()
    if [ $processor = aarch64 ]; then
        with+=(--config "patch.crates-io.aubio-sys.path='$aubio'" -Z lockfile-path --config "resolver.lockfile-path='$PWD/target/Cargo.lock'")
    fi
    # No standard library for that processor here: made from its source, that comes with
    # this Rust.
    [ -d "$(rustc --print sysroot)/lib/rustlib/$target/lib" ] || with+=(-Z build-std=std,panic_abort)
    RUSTC_BOOTSTRAP=1 cargo build --release --bin MonaPet --target $target $with
    built+=(target/$target/release/MonaPet)
done

out=target/package
app=$out/image/MonaPet.app
rm -rf $out
mkdir -p $app/Contents/MacOS $app/Contents/Resources
lipo -create $built -output $app/Contents/MacOS/monapet
cp ../app/src-tauri/icons/icon.icns $app/Contents/Resources/
sed "s/VERSION/$version/" macos/Info.plist > $app/Contents/Info.plist
codesign --force --sign - --options runtime $app
codesign --verify --strict $app

ln -s /Applications $out/image/Applications
hdiutil create -quiet -volname MonaPet -srcfolder $out/image -format UDZO -ov $out/MonaPet_${version}_universal.dmg
echo "$PWD/$out/MonaPet_${version}_universal.dmg"
