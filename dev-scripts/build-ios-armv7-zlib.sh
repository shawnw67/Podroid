#!/usr/bin/env bash
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: $0 /path/to/zlib-1.4.tar.gz /path/to/libz.1.dylib" >&2
    exit 1
fi

archive=$1
output=$2
digest=02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584
printf '%s  %s\n' "$digest" "$archive" | shasum -a 256 -c -
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "$archive" -C "$work"
source_dir="$work/zlib-1.4"
sdk=$(xcrun --sdk iphoneos --show-sdk-path)
target=(-target armv7-apple-ios6.0 -marm -isysroot "$sdk")

objects=()
for name in adler32 compress crc32 deflate gzclose gzlib gzread gzwrite infback inffast inflate inftrees trees uncompr zutil; do
    object="$work/$name.o"
    xcrun clang "${target[@]}" -Oz -fno-stack-protector -DHAVE_UNISTD_H -DHAVE_STDARG_H \
        -c "$source_dir/$name.c" -o "$object"
    objects+=("$object")
done

# Current iPhone SDKs have no armv7 libSystem. The guest resolves the imports.
stub="$work/libSystem.tbd"
{
    printf '%s\n' '--- !tapi-tbd' 'tbd-version: 4' 'targets: [ armv7-ios ]' \
        'install-name: /usr/lib/libSystem.B.dylib' 'exports:' '  - targets: [ armv7-ios ]' \
        '    symbols:'
    {
        printf '%s\n' dyld_stub_binder
        for object in "${objects[@]}"; do
            xcrun nm -ju "$object"
        done
    } | sort -u | sed 's/^/      - /'
    printf '%s\n' '...'
} > "$stub"

xcrun clang "${target[@]}" -dynamiclib -nostdlib \
    -Wl,-install_name,/usr/lib/libz.1.dylib -Wl,-current_version,1.4 -Wl,-compatibility_version,1.0 \
    -Wl,-no_adhoc_codesign "${objects[@]}" "$stub" -o "$output"
cp "$source_dir/LICENSE" "$(dirname "$output")/COPYING.libz"
