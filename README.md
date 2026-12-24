<p align="center"><img src="app/src/icons/icon.png" alt="OSM on Logos logo: a yellow map pin holding a network of mirrored nodes" width="112"></p>

# OSM on Logos: decentralized OpenStreetMap distribution

OpenStreetMap is the free, community-built map of the world. But to download
chunks of it, almost everyone depends on one host: Geofabrik. This project
puts that same map data on the Logos network instead, with each region's
checksum pinned on-chain so anyone can host a copy, verify it hasn't been
tampered with, and fetch it without trusting a single server.

26 regions across 25 countries are live on the Logos testnet right now. The
registry is deployed on testnet v0.4, and each region's map data is stored on
a Logos Storage node with its checksum recorded on-chain. You can browse the
registry, fetch any region, and verify the data yourself without a wallet.

Public storage node: `http://103.45.247.114:8082` (read-only; temporary, host expires 2026-12-29)
Sequencer: `https://testnet.lez.logos.co`

## What it does

| Lifecycle step | Where |
|---|---|
| Discover the closed region set against Geofabrik's live index | `osm-sdk` `geofabrik` + `osm` |
| Host: download, verify published MD5, store in Logos Storage | `osm-sdk` `osm::OsmClient::host_region` |
| Bulk hosting with per-region opt-out | `host_regions_bulk` |
| Register on LEZ (single + batch, permissionless, append-only mirrors) | `methods/osm` guest + `osm-sdk` `registry` |
| Query by region, parent, or CID | registry accounts + `cli` |
| Fetch from storage by CID, re-verify MD5, import locally | `fetch_snapshot` + `import_local` |
| Update check against Geofabrik's published version | `update_check` |

## Repository layout

```
osm-sdk/            the reusable SDK crate (logos-osm): regions, geofabrik,
                    verify, storage, registry, osm facade, ffi (C ABI)
cli/                `osm` command-line: the whole lifecycle from a terminal
methods/osm-core/   shared types + the frozen region table (host+guest)
methods/osm/        the LEZ RISC0 guest program (osm_registry)
methods/osm-host/   host-side embed of the committed guest ELF + program id
tools/guest-builder the only rebuild path for the guest artifact
module/             Logos Core module plugin (dlopens the SDK cdylib)
app/                Basecamp QML app (registrar + consumer tabs)
examples/           consumer-app: the minimal embedding example (SDK module
                    only, resolves a region to its CID, hosts nothing)
idl/                osm_registry.idl.json (SpelIdl schema)
tests/              integration tests: live sequencer lifecycle, off-chain
                    e2e (hermetic + real Codex), CU cycle profile
scripts/            build-ffi.sh, package-basecamp.sh, smoke_lgx.sh
docs/               cli-reference.md, CU_COSTS.md
```

## The region set

72 regions (48 countries + 24 subregions) forming a non-overlapping
partition of the world. Countries Geofabrik itself decomposes are represented
by their parts under a top-level parent: `us` has 8 states, `india` has 6
zones, `china` has 6 provinces, `russia` has 4 districts. The table is frozen
in `methods/osm-core/src/set.rs`, re-exported as `logos_osm::regions`, and
embedded in the guest program. The chain itself rejects any region outside
the set, and `parent`/`level` on-chain come from the table, never from the
client's claim.

```console
$ osm regions --parent us
us/california  north-america  https://download.geofabrik.de/north-america/us/california-latest.osm.pbf
us/texas       north-america  https://download.geofabrik.de/north-america/us/texas-latest.osm.pbf
...
```

## Integrity model

Map data is public, nothing is encrypted. Integrity and provenance are the
product.

- Geofabrik's published MD5 is downloaded and the PBF is verified against it
  before storing. The checksum is recorded on-chain next to the storage CID.
  A consumer that fetches the snapshot re-verifies the same MD5. A mismatch
  is a hard error, never a silent pass (tamper test included).
- Versions are Geofabrik's snapshot dates, recovered from the
  `X-Derived-From` response header or the dated filename inside the `.md5`
  body, normalized to `YYYYMMDD`.
- The registry is append-only. Each registration appends a mirror (registrar,
  CID, checksum, version, timestamp) to the region's on-chain entry. Nothing
  is overwritten. History is capped at 32 mirrors (oldest pruned).
- Permissionless hosting. Any signer may mirror any region in the set. Who
  mirrored which region, when, and at which version is public on-chain, so
  anyone can audit the fleet without trusting any single host.

## The LEZ program

One RISC0 guest (`methods/osm/src/bin/osm_registry.rs`), an LEZ v0.4 actor
(`lee_core::actor_entrypoint!`): the registry PDA is the root actor and
sync-messages each region PDA, which appends mirrors only for messages from
its own program's registry. The v0.4 deployment below went live on
2026-12-23.

- `Init { owner }` - one-time registry initialization.
- `RegisterRegion { registrar, registration }` - append one mirror to one region PDA; the guest checks the registrar's grant.
- `RegisterRegionsBatch { registrar, registrations }` - up to 24 regions per tx.

Accounts are PDAs derived from `(program_id, seed)`: one registry PDA
(`/OSM/REGISTRY/V1/SEED/0000000000`) plus one PDA per region
(`SHA-256("osm-region:" || path)`). The committed artifact is
`methods/osm-host/osm_registry.bin` with the program id pinned in its
`build.rs`:

```
e4a00dc9c4123cc18bd13ca1e0597cdf6e7d145f51084d11cb3b6404083e324d
```

Rebuild path: `tools/guest-builder` (needs the risc0 toolchain; CI embeds
the committed artifact instead).

### Deployed on the public LEZ testnet (v0.4)

The registry is live on Logos testnet v0.4 with **27 verified region entries
across 26 countries**, deployed 2026-12-23. Each entry has its Geofabrik
MD5 and Logos Storage CID recorded on-chain, and each hosted blob can be fetched and hash-verified from
a publicly reachable storage node.

| Item | Value |
|---|---|
| Sequencer | `https://testnet.lez.logos.co` |
| Program account | [`GUeHm9sxNucLvddwe8nbbbuzG6ZTyGkyhVFhykGmFaz3`](https://explorer.testnet.lez.logos.co/account/GUeHm9sxNucLvddwe8nbbbuzG6ZTyGkyhVFhykGmFaz3) |
| Program account (hex) | `e5f426063b8c8092fecb95f6459cbe728df5879574245bcca252cb1ce5842ca0` |
| Guest image ID | `e4a00dc9c4123cc18bd13ca1e0597cdf6e7d145f51084d11cb3b6404083e324d` |
| Registrar (signer) | `e3762264a88c01d6c55edb753653bfe54a609b089937779152143ba503c6b1df` (`GJv2WVZARxHgv7ivuRsppmtTLQmeYoVbMs3h7RdkvcVc`) |
| Public storage node | `http://103.45.247.114:8082` (read-only proxy, writes/debug blocked; temporary, host expires 2026-12-29) |
| Hosted blobs | 29 PBF snapshots (42 total including test artifacts) |

#### Registered regions (27 entries, 26 countries)

26 country-level entries: Switzerland, Denmark, Portugal, Greece, Hungary,
Romania, Bulgaria, Belarus, Mexico, South Korea, Thailand, Vietnam,
Philippines, Pakistan, Bangladesh, Iran, Argentina, Colombia, Peru, Chile,
South Africa, Egypt, Kenya, Morocco, Ethiopia, Nigeria.

1 subregion: `china/henan`.

Fresh 20261222 mirrors were hosted and anchored for `china/henan`,
Ethiopia, Pakistan, Bulgaria, and Nigeria (Nigeria's first registration)
in block 28044; the remaining entries point at the earlier hosted
mirrors.

Read any entry directly from the chain:

```sh
osm --program-account GUeHm9sxNucLvddwe8nbbbuzG6ZTyGkyhVFhykGmFaz3 \
   --sequencer https://testnet.lez.logos.co \
   lookup --region china/henan
```

Fetch a hosted blob by its on-chain CID and verify the MD5:

```sh
curl -o henan.osm.pbf \
  http://103.45.247.114:8082/api/storage/v1/data/zDvZRwzkwXzgs1k65JVtmB9oUhm3TwPEszHRrciQw7w3o5NJKtfP/network/stream
md5sum henan.osm.pbf   # 8760327c8ce51b93f4efeaa89d4797d9 (52,128,072 bytes)
```

The earlier v0.3 deployment did not carry over to the v0.4 testnet; the
entries above were re-registered against the existing hosted mirrors.

Deploying the guest program with the LEZ wallet CLI needs patient polling
in the wallet config: the default `seq_tx_poll_max_blocks` (5) is tighter
than the public testnet's block interval, so segment finalization stalls
and leaves orphaned segment accounts behind. Set these in the deployment
wallet's `wallet_config.json` before deploying (the same values the CLI
and examples pass as overrides):

```json
"seq_poll_timeout": "3s",
"seq_tx_poll_max_blocks": 200,
"seq_poll_max_retries": 2000,
"seq_poll_max_block_amount": 100
```

## Setup

This section walks through everything you need to host and register OSM
regions: the prerequisites, installing the CLI, running a storage node, and
your first host and register cycle. For the Basecamp app path, see
[Basecamp app + module](#basecamp-app--module) below.

### Prerequisites

| Requirement | What it is | Where to get it |
|---|---|---|
| **Rust** (1.98+) | Compiles the CLI and SDK | [rustup.rs](https://rustup.rs) |
| **Logos Storage (Codex)** | Stores PBF files, serves them by CID | [Storage docs](https://logos-storage-docs.netlify.app/tutorials/storage-module/) or the Docker command below |
| **LEZ wallet** | Signs and submits registration transactions on the LEZ chain | [Run an app docs](https://docs.logos.co/run-an-app) (wallet setup) or mine/fund on testnet |
| **Testnet LEZ** | The chain the registry is deployed on | `https://testnet.lez.logos.co` (public, read-only queries need no wallet) |

You do **not** need a wallet or testnet tokens to browse the registry or
fetch regions. You only need a funded wallet to **register** (host and write
to the chain).

### 1. Install the CLI

```sh
git clone https://github.com/aegonmyy/logos-osm.git
cd logos-osm
cargo build -p logos-osm-cli

# The binary is at target/release/osm (or target/debug/osm)
# Optionally symlink it:
sudo ln -sf "$(pwd)/target/release/osm" /usr/local/bin/osm
```

Full command reference: [`docs/cli-reference.md`](docs/cli-reference.md).

### 2. Run a Logos Storage node (Codex)

You need a storage node to host PBF files. The easiest way is Docker:

```sh
docker run -d --name osm-codex -p 8080:8080 -e NAT_IP_AUTO=false \
  --entrypoint /usr/local/bin/storage \
  codexstorage/nim-codex@sha256:25d9409b591da37200896e68fd9e4c591566f1ad0a80c0633c6cd5011ae56edb \
  --api-bindaddr=0.0.0.0 --api-port=8080
```

This starts a Codex storage node on port 8080. Verify it is running:

```sh
curl http://127.0.0.1:8080/api/storage/v1/data?list=true
# Should return {"content":[]} on a fresh node
```

For the full storage setup guide, see the
[Logos Storage module tutorial](https://logos-storage-docs.netlify.app/tutorials/storage-module/).

### 3. Set up your LEZ wallet

To register regions on-chain, you need a LEZ wallet with testnet tokens.
Follow the [Run an app guide](https://docs.logos.co/run-an-app) to create a
wallet and fund it. The CLI looks for the wallet at
`~/.logos-osm/wallet/` by default (containing `config.json` and a `storage/`
directory).

If you just want to browse the registry or fetch regions, skip this step.
Those operations are read-only and need no wallet.

### 4. Host and register your first region

Set your environment variables:

```sh
export OSM_STORAGE_URL=http://127.0.0.1:8080
export OSM_PROGRAM_ACCOUNT=GUeHm9sxNucLvddwe8nbbbuzG6ZTyGkyhVFhykGmFaz3
export OSM_SEQUENCER=https://testnet.lez.logos.co
```

Browse the region set (no wallet needed):

```sh
osm regions                    # the 72-region closed set
osm regions --parent us        # US subregions
osm lookup --region germany    # read germany's on-chain entry
```

Host a region (downloads from Geofabrik, verifies MD5, stores in your Codex
node, prints the registration transaction):

```sh
osm host germany --registrar <your-account-hex32>
```

Register it on-chain (signs with your wallet and submits to the sequencer):

```sh
osm register germany --registrar <your-account-hex32> --sign
```

That is the full cycle. The region is now hosted in your storage node and
registered on the LEZ chain with its CID and checksum pinned. Anyone on the
network can look it up and fetch it.

To bulk host and register multiple regions at once:

```sh
osm host-bulk --regions germany,france,spain --registrar <your-account-hex32>
osm register-bulk --regions germany,france,spain --registrar <your-account-hex32> --sign
```

To fetch a region someone else has hosted (using the CID and checksum from
the on-chain registry):

```sh
osm lookup --region china/henan    # get the CID and checksum
osm fetch china/henan --cid <cid> --checksum <md5hex>
```

### 5. Or use the Basecamp app instead

If you prefer a GUI over the CLI, install the modules in
[Logos Basecamp](https://github.com/logos-co/logos-basecamp):

1. Add the catalog (Settings, Package Repositories):
   ```
   https://raw.githubusercontent.com/aegonmyy/logos-modules-release-base/main/logos-repo.json
   ```
2. Install `osm` (the SDK) and `osm_app` (the distribution app).
   If you only need to resolve regions to their CIDs without the full
   distribution app, install `osm` and `osm_consumer` instead.
3. Pick a wallet for registering regions (browsing, fetching, and
   restoring need none). Two options, either works:
   - **Wallez** (approvals in your wallet app): offered as an
     optional package in the osm_app install dialog, checked by
     default, through this catalog includes. No extra catalog
     needed. It ships only for Linux x86_64 and macOS Apple
     Silicon. Create/restore and unlock your vault, then press
     **Connect Wallez** in this app. The connected account becomes
     your registrar; anchoring asks Wallez to approve each
     registration.
   - **Built-in app wallet** (no install): press **Use app wallet**
     to generate or import a wallet stored at `~/.logos-osm/wallet/`.
     It signs registrations itself. This is the path on Windows and
     whenever Wallez is not installed. It is a testnet convenience
     wallet with no password you choose yet, so anyone who can read
     this device's files could use it; do not put anything of real
     value in it.
   A new registrar account starts empty either way: **Claim faucet
   top-up** in the header funds its first registration fee (one claim
   per account per day, only while the balance is low).
   Storage is detected automatically: your local
   Logos Storage node when it answers, otherwise the public read-only
   node for downloads. Endpoint overrides (storage, public node,
   faucet, Geofabrik) live under Advanced settings in the Connect
   section. The faucet URL defaults to the hosted faucet
   (`http://103.45.247.114:8085`, temporary, host expires
   2026-12-29) so Claim works out of the box; advanced settings
   override it and clearing it disables the faucet. See
   [`docs/faucet.md`](docs/faucet.md).

The app has three tabs: Host/Registrar (host and register regions), Regions
(browse the set and see on-chain status), and Consumer (fetch, import,
update check).

Demo video: https://youtu.be/mW0M1lPDjpo

## Basecamp app + module (technical)

`module/` is a Logos Core module plugin (universal interface) that dlopens
`liblogos_osm.so` and forwards ops over the FFI C ABI
(`logos_osm_invoke`). `app/` is the QML app with three tabs: **Host /
Registrar** (open, discover, regions, host, host-bulk, register,
register-bulk, init), **Regions** (the closed set with each region's
on-chain status via `lookup`), and **Consumer** (fetch, import, update,
catalog). It talks to the module over LogosAPIClient.

`examples/consumer-app/` is the minimal embedding example: a module that
depends on `osm` and does nothing but enumerate the set and resolve a region
to its CID. It is the shape most apps that want map data will take. It is
published to the catalog as `osm_consumer` v1.0.0, so you can install it in
Basecamp alongside `osm` without building from source.

### Build locally

```sh
nix build .#osm-lgx .#osm-app-lgx   # .lgx bundles (root flake)
nix build ./app#lgx-portable        # the app alone (app/flake.nix)
./scripts/build-ffi.sh              # liblogos_osm.so for the module
./scripts/smoke_lgx.sh              # full-chain smoke (plugin + Rust core)
```

## Tests and CI

```sh
cargo test --workspace --lib --bins --exclude osm-guest-builder
node tests/qml/journey.test.mjs   # headless app journey logic
cargo test -p osm-integration-tests --test offchain_live
cargo test --release -p osm-integration-tests --test cycle_profile -- --ignored
```

CI (`.github/workflows/ci.yml`) runs five jobs: unit tests and hermetic
off-chain lifecycle, live e2e with a standalone Docker sequencer and real
Codex node, the CU cycle profile, a macOS run that checks the cdylib loads
and dispatches, and the .lgx bundle build with a callable smoke test. See
`docs/CU_COSTS.md` for measured per-instruction costs.

## Origin

This project began as a submission for Logos proposal LP-0018 (OpenStreetMap
integration) and is maintained in the open. New mirrors and registrars are
welcome; see the Setup section above for the full host-and-register cycle.

## License

MIT OR Apache-2.0.
