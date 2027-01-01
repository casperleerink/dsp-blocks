#!/bin/sh
set -eu
cd "$(dirname "$0")"

case "$(uname -sm)" in
"Darwin arm64") platform=aarch64-macos sum=225fea0c00601820a3e6a61a6cc1ad7556c48c4aaab18058901470aaf2524fbf ;;
"Darwin x86_64") platform=x86_64-macos sum=e62ccab87aa7276cb3acd9e295fb00eee9e29ad1f4f53e1d117af6a6f47e3e89 ;;
"Linux aarch64") platform=aarch64-linux sum=5d4362d027f65428c39c2b79fd1f59c757770efdff33dacd6e419c56efad6bc3 ;;
"Linux x86_64") platform=x86_64-linux sum=a700878350b2bd6ac51396504acb7c5ef89817dd8e72f9e8a7be5888396c65e2 ;;
*) echo "no Wasmtime for $(uname -sm)" >&2 && exit 1 ;;
esac

vendor=src/vendor
if [ ! -f "$vendor/$sum" ]; then
    wasmtime=wasmtime-v52.0.1-$platform-c-api
    download=$(mktemp -d)
    trap 'rm -rf "$download"' EXIT
    curl -fsSL -o "$download/$sum" "https://github.com/bytecodealliance/wasmtime/releases/download/v52.0.1/$wasmtime.tar.xz"
    echo "$sum  $download/$sum" | shasum -a 256 -c - >/dev/null
    rm -rf "$vendor"
    mkdir -p "$vendor/lib"
    tar -xJf "$download/$sum" -C "$vendor/lib" --strip-components 2 "$wasmtime/lib/libwasmtime.a"
    touch "$vendor/$sum"
fi

(cd compile && blood run compile.embed.main)
blood build dsp.main -o build/dsp
