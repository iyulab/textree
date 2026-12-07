#!/bin/sh
# Builds the native library for one platform, as the NuGet package carries it.
#   dotnet/scripts/build-native.sh <rid>
#     linux-x64 linux-arm64 linux-musl-x64 linux-musl-arm64   in a container (needs Docker)
#     osx-x64 osx-arm64                                       on macOS
#     win-x64 win-arm64                                       on Windows, in Git Bash
# Output: target/native/<rid>/<library>. To pack, once every platform is there:
#   dotnet pack dotnet/Textree.sln -c Release -p:TextreeNativeRoot=<repository>/target/native
# To run the .NET projects on one other platform: -p:TextreeNativeLibrary=<that file>.
set -eu
rid="${1:?usage: build-native.sh <rid>}"
cd "$(dirname "$0")/../.."
out="target/native/$rid"
mkdir -p "$out"
export CARGO_PROFILE_RELEASE_STRIP=symbols

# The oldest C library in use decides where the result runs: glibc 2.28, musl 1.2.
in_container() { # <platform> <image> <rustflags>
  docker run --rm --platform "linux/$1" -v "$PWD:/src" -w /src \
    -e CARGO_PROFILE_RELEASE_STRIP -e RUSTFLAGS="$3" -e CARGO_TARGET_DIR="/src/target/build-$rid" "$2" sh -ec '
      curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal
      ~/.cargo/bin/cargo build --release --locked -p textree-ffi'
  cp "target/build-$rid/release/libtextree_ffi.so" "$out/"
}

on_host() { # <target> <library>
  rustup target add "$1"
  cargo build --release --locked -p textree-ffi --target "$1"
  cp "target/$1/release/$2" "$out/"
}

case "$rid" in
  linux-x64) in_container amd64 quay.io/pypa/manylinux_2_28_x86_64 "" ;;
  linux-arm64) in_container arm64 quay.io/pypa/manylinux_2_28_aarch64 "" ;;
  # Rust links musl statically by default, and then there is no shared library to build.
  linux-musl-x64) in_container amd64 quay.io/pypa/musllinux_1_2_x86_64 "-C target-feature=-crt-static" ;;
  linux-musl-arm64) in_container arm64 quay.io/pypa/musllinux_1_2_aarch64 "-C target-feature=-crt-static" ;;
  osx-x64) MACOSX_DEPLOYMENT_TARGET=11.0 on_host x86_64-apple-darwin libtextree_ffi.dylib ;;
  osx-arm64) MACOSX_DEPLOYMENT_TARGET=11.0 on_host aarch64-apple-darwin libtextree_ffi.dylib ;;
  # The C runtime is linked in, so no Visual C++ redistributable is needed.
  win-x64) RUSTFLAGS="-C target-feature=+crt-static" on_host x86_64-pc-windows-msvc textree_ffi.dll ;;
  win-arm64) RUSTFLAGS="-C target-feature=+crt-static" on_host aarch64-pc-windows-msvc textree_ffi.dll ;;
  *) echo "unknown platform: $rid" >&2; exit 2 ;;
esac
ls -l "$out"
