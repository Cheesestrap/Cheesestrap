#!/usr/bin/env bash
# Builds the rust half for every kind of phone, gradle then packs the app.
# Needs ANDROID_HOME and ANDROID_NDK_HOME.
set -euo pipefail
cd "$(dirname "$0")"

bin=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin)
api=26
# newer phones use bigger memory pages
flags="-C link-arg=-Wl,-z,max-page-size=16384"

build() {
    local target=$1 abi=$2 linker=$3 name
    name=$(echo "$target" | tr a-z- A-Z_)
    env "CARGO_TARGET_${name}_LINKER=$bin/$linker$api-clang" \
        "CARGO_TARGET_${name}_RUSTFLAGS=$flags" \
        cargo rustc --lib --release --locked --target "$target" --crate-type cdylib
    install -D "target/$target/release/libcheesestrap.so" \
        "app/src/main/jniLibs/$abi/libcheesestrap.so"
}

# the emulator needs no other
if [ -z "${CHEESE_EMULATOR:-}" ]; then
    build aarch64-linux-android arm64-v8a aarch64-linux-android
    build armv7-linux-androideabi armeabi-v7a armv7a-linux-androideabi
fi
build x86_64-linux-android x86_64 x86_64-linux-android

gradle --no-daemon --console=plain :app:lintRelease :app:assembleRelease
