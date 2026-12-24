# Windows build status

The catalog `osm` package currently has no `windows-x86_64` variant.
The vendored `module/vendor/x86_64-windows/logos_osm.dll` is a
pre-v0.4 build (November, no `actor_states` marker) and is excluded
from `scripts/check-vendored-core.sh` for exactly that reason. Do not
ship it: registry reads against the v0.4 testnet fail with it.

## What blocks the rebuild

Rebuilding from current source via
`.github/workflows/build-windows-cdylib.yml` +
`scripts/build-windows-cdylib.sh` (mingw-posix cross from Linux)
compiles everything and fails at the final link, reproducibly:

- Run 51537070457 (circuits artifact v0.5.3): 1,189 undefined
  references.
- Run 51539797127 (artifact refreshed to v0.5.7, matching
  `Cargo.lock`): 1,206 undefined references.
- Run 51542385013 (link through the `g++-posix` driver with
  `-static-libstdc++`): identical 1,206.

All undefined references come from one object,
`poc_local.o` inside the prebuilt `poc.lib` of
`logos-blockchain-circuits` (v0.5.7 windows-x86_64 artifact). It
references, among others:

- `nlohmann::json_abi_v3_12_0::basic_json<...>::json_value::destroy`,
  `~basic_json`, and the `detail::*_error` exception destructors —
  nlohmann/json is header-only, but this object defines none of
  those symbols itself, so they must come from a separately compiled
  json translation unit or a matching libstdc++.
- `std::__cxx11::to_string`, `std::__cxx11::basic_string`
  operations, `std::ctype`, `std::system_error` — the new-ABI
  libstdc++ symbols.
- `__imp___acrt_iob_func` and `fstat64i32` — UCRT, not msvcrt.

Upstream builds that artifact on `windows-latest` with MSYS2
(`mingw-w64-x86_64-toolchain`, which is UCRT-based) plus a downloaded
nlohmann `json.hpp` v3.12.0 and `mman-win32` for `mmap`/`munmap`.
Ubuntu's mingw-w64 is msvcrt-based, so its libstdc++ does not carry
the symbols the prebuilt object needs, and no `-lstdc++` ordering or
driver choice fixes an ABI/CRT mismatch.

## Options to restore the variant

1. **Build on a Windows runner with MSYS2 UCRT64** (mirror upstream):
   `windows-latest` + `msys2/setup-msys2` with the ucrt64 toolchain,
   Rust `x86_64-pc-windows-gnu` target, linker/CC/CXX pointed at the
   ucrt64 gcc/g++. The script needs an MSYS2 branch (no `apt-get`,
   no `-posix` suffixes). This is the most faithful route; expect
   RocksDB and rapidsnark static linking to need iteration.
2. **Compile the missing json TU ourselves**: download nlohmann
   `json.hpp` v3.12.0 in the script, compile a small translation
   unit that instantiates the referenced `basic_json` members, and
   link it. This only helps if the libstdc++/UCRT mismatch is also
   solved, so it is not sufficient alone on Ubuntu mingw.
3. **Upstream fix**: ask logos-blockchain-circuits to ship a
   self-contained windows artifact (json symbols defined in
   `poc.lib`, or document the exact toolchain consumers must use).
   Wallez's Windows build is paused for a related rapidsnark
   Windows issue, so this may land with that work.
4. **cfg out the poc circuit on Windows**: the OSM core does not
   prove poc statements itself; if the wallet stack can build
   without `logos-blockchain-circuits-poc-sys` on Windows, the DLL
   links without the offending object. That is a dependency-graph
   change in the LEZ wallet stack, not in this repo.

Until one of these lands, the release workflow must not re-add a
`windows-x86_64` variant, and Windows consumers cannot install
`osm`/`osm_app`. A consumer app that requires `osm >= 1.8.1` should
cfg-gate that dependency on Windows (or ship a reduced Windows
build) rather than fail installation for every Windows user.

## Verification when it does build

Commit the DLL to `module/vendor/x86_64-windows/`, add it back to
`CORES` in `scripts/check-vendored-core.sh`, then verify the
packaged core before publishing: load the DLL (wine or a
windows-latest CI job), dispatch `regions` and a `lookup` for a
registered region (e.g. `denmark`), and require `ok: true` with the
registry entry. Only then re-add the `windows-x86_64` variant in
the catalog release workflow.
