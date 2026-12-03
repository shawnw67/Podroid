#!/usr/bin/env python3
"""Build LLVM libc++ 3.6.2 as a 32-bit iOS guest dylib.

Inputs are the official libcxx and libcxxabi source tarballs at
https://releases.llvm.org/3.6.2/. Requires Xcode clang, nm, and an iOS SDK.
The libcxxabi archive supplies headers only; PomeHLE resolves ABI exports.
"""
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from pathlib import Path
import argparse
import re
import shutil
import subprocess
import tarfile
import tempfile

ARCHIVES = (
    ("libcxx-3.6.2.src.tar.xz", "52f3d452f48209c9df1792158fdbd7f3e98ed9bca8ebb51fcd524f67437c8b81"),
    ("libcxxabi-3.6.2.src.tar.xz", "6fb48ce5a514686b9b75e73e59869f782ed374a86d71be8423372e4b3329b09b"),
)


def extract_sources(archives, work):
    for name, digest in ARCHIVES:
        archive = archives / name
        if sha256(archive.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Unexpected source archive hash for {archive}")
        with tarfile.open(archive) as source:
            members = source.getmembers()
            for member in members:
                name = Path(member.name)
                if name.is_absolute() or ".." in name.parts or not (member.isfile() or member.isdir()):
                    raise ValueError(f"Unexpected archive member: {member.name}")
            source.extractall(work, members=members)


def fix_hash_table(source):
    # The 3.6.2 out-of-line constructor definitions omit a term from their
    # declarations' noexcept conditions. Clang now diagnoses the mismatch.
    header = source / "include" / "__hash_table"
    contents = header.read_text()
    for kind in ("default", "move"):
        first_node = f"is_nothrow_{kind}_constructible<__first_node>::value &&\n"
        hasher = f"is_nothrow_{kind}_constructible<hasher>::value"
        allocator = f"is_nothrow_{kind}_constructible<__node_allocator>::value"
        contents, changes = re.subn(
            rf"({re.escape(first_node)})( +)({re.escape(hasher)})",
            rf"\1\2{allocator} &&\n\2\3",
            contents,
        )
        if changes != 1:
            raise ValueError(f"Expected one noexcept correction for {kind}")
    header.write_text(contents)


def build(archives, output, sdk):
    with tempfile.TemporaryDirectory(prefix="pomehle-libcxx-") as temp:
        work = Path(temp)
        extract_sources(archives, work)
        source = work / "libcxx-3.6.2.src"
        abi = work / "libcxxabi-3.6.2.src" / "include"
        fix_hash_table(source)

        target = ["clang++", "-target", "armv7-apple-ios6.0", "-marm", "-isysroot", sdk]
        compile_flags = [
            "-std=c++11", "-Oz", "-fno-stack-protector", "-nostdinc++",
            "-isystem", str(source / "include"), "-isystem", str(abi),
            "-D_LIBCPP_BUILDING_LIBRARY",
        ]

        def compile_one(file):
            obj = work / f"{file.stem}.o"
            subprocess.run([*target, *compile_flags, "-c", str(file), "-o", str(obj)], check=True)
            return obj

        with ThreadPoolExecutor(max_workers=6) as pool:
            objects = list(pool.map(compile_one, sorted((source / "src").glob("*.cpp"))))

        # The modern iOS libSystem.tbd has no armv7 slice. Generate a link-time
        # stub for the guest calls, with the install name PomeHLE recognizes.
        symbols = {"dyld_stub_binder"}
        for obj in objects:
            symbols.update(subprocess.check_output(["nm", "-ju", str(obj)], text=True).splitlines())
        link_stub = work / "libSystem.tbd"
        link_stub.write_text(
            "--- !tapi-tbd\n"
            "tbd-version: 4\n"
            "targets: [ armv7-ios ]\n"
            "install-name: '/usr/lib/libSystem.B.dylib'\n"
            "current-version: 1\n"
            "compatibility-version: 1\n"
            "exports:\n"
            "  - targets: [ armv7-ios ]\n"
            f"    symbols: [ {', '.join(repr(s) for s in sorted(symbols))} ]\n"
            "...\n"
        )
        subprocess.run(
            [
                *target, "-dynamiclib", "-nostdlib",
                "-Wl,-install_name,/usr/lib/libc++.1.dylib",
                "-Wl,-current_version,1.0", "-Wl,-compatibility_version,1.0",
                "-Wl,-dead_strip", "-Wl,-no_adhoc_codesign",
                *(str(obj) for obj in objects), str(link_stub), "-o", str(output),
            ],
            check=True,
        )
        shutil.copyfile(source / "LICENSE.TXT", output.with_name("COPYING.libcxx"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", type=Path, help="Directory containing both LLVM source tarballs")
    parser.add_argument("output", type=Path, help="Destination libc++.1.dylib")
    parser.add_argument("--sdk")
    args = parser.parse_args()
    sdk = args.sdk or subprocess.check_output(
        ["xcrun", "--sdk", "iphoneos", "--show-sdk-path"], text=True,
    ).strip()
    build(args.archives.resolve(), args.output.resolve(), sdk)
