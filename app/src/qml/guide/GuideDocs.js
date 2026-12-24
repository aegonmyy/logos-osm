// The bundled guide documents, rendered by the Guide tab.
//
// The markdown lives here as string constants (a .pragma library is read by
// the QML engine's type loader, the same channel that loads this file's
// neighbors — it works inside the Basecamp sandbox). Runtime file reads were
// the other candidate: QML's XMLHttpRequest is disabled for local files by
// default in Qt 6, and the sandboxed engine's network stack denies every
// request, so loading guide/*.md off disk had no working path. See STATE.md
// (v1.3.4) for the verification.
//
// Formatting note: code samples use 4-space indented blocks so the file
// needs no escaped backticks.

.pragma library

const docs = {
    "how-it-works": {
        title: "How the distribution works",
        body: `# How the distribution works

OpenStreetMap publishes the whole planet in one enormous file. What a map
app usually wants is one country, or one state, at a time. This module
moves those regional files between three cooperating pieces:

- **Hosts** download a region from Geofabrik (the long-standing mirror of
  OpenStreetMap extracts), check the bytes against the published MD5
  checksum, and store them in Logos Storage — a blob store where a file's
  content hash is its address (the CID).
- **The registry** is a small program on the LEZ chain. It records who
  hosted what: one entry per region holding the CID, the checksum, and a
  version number. Reading it needs no wallet, only a network connection.
- **Consumers** pick a region, read its registry entry, fetch the bytes
  from storage, and verify the checksum again on arrival before importing.

## The trust triangle

Each leg covers the others:

1. **Geofabrik is the ground truth.** It publishes both the region file
   and its MD5. Bytes altered anywhere along the way produce a different
   checksum and fail the check.
2. **The chain is the permanent record.** A registration cannot be edited
   or quietly deleted afterwards. The entry says: this CID, this
   checksum, this version, filed by this registrar.
3. **The MD5 check is the delivery verification.** The consumer recomputes
   the checksum of what actually arrived and compares it with the
   registered one. Matching bytes prove the delivery is the thing that
   was registered.

## What a registrar is

A registrar is the public account ID that files registrations — an
address, 64 hex characters. Anyone can be one; filing is permissionless
and the registry keeps every distinct registrar a region gathers
(adoption likes three or more). The registrar signs the registration
transaction with their wallet. With Wallez connected, this app builds
the transaction and hands it over for signing; it never sees a Wallez
private key. With the built-in app wallet, the keys live in a wallet
file on this device and the app signs itself.

## Why Wallez signs, and how the app wallet differs

With Wallez, the app assembles *what* should be registered, and Wallez
decides *whether* to sign it. Your keys stay in Wallez, in whatever
storage it keeps them in. A bug in this module can produce a wrong
transaction; it cannot produce a Wallez signature.

The built-in app wallet is the convenient fallback: no install, no
approval step, and the app holds the keys in ~/.logos-osm/wallet/ on
this device. It is a testnet convenience wallet with no password you
choose yet, so anyone who can read this device's files could use it.
Do not put anything of real value in it.`

},
    "wallet": {
        title: "Which wallet do you need?",
        body: `# Which wallet do you need?

Browsing regions, fetching snapshots, and restoring them need no wallet
at all. A wallet is only needed to **register** a region on-chain
(anchoring): the registration transaction must be signed by the
registrar account, and that account needs a small balance for the fee.
There are two ways to sign, and either works.

## Option A: Wallez (approvals in your wallet app)

Wallez is a separate Basecamp wallet. This app declares its core
module as an optional dependency, so Basecamp can offer it alongside
this app where the Evice catalog is available; it only ships for
Linux x86_64 and macOS Apple Silicon. When Wallez is not installed,
the header shows **Wallez not installed** greyed out instead of an
active Connect button, and the built-in app wallet is the primary
action. To install Wallez yourself:

1. In Basecamp, open Settings, Package Repositories, and add the Evice
   catalog:
   https://raw.githubusercontent.com/evice-labs/evice-catalog/main/logos-repo.json
2. Install **Wallez Module** and **Wallez**.
3. Open Wallez, create or restore your vault, and unlock it. Fund a
   Public account if it is empty.
4. Back here, press **Connect Wallez** and approve the connection. The
   connected account becomes your registrar, and each anchoring asks
   Wallez to approve the registration.

If Wallez is locked or not set up, connecting fails with a plain
message saying which. Nothing breaks: use Option B.

## Option B: the built-in app wallet (no install)

Press **Use app wallet** (or Setup wallet in the Connect section) to
generate a fresh wallet inside this app, or import one from a recovery
phrase. It is stored at ~/.logos-osm/wallet/ and signs registrations
itself, with no approval step. Write the recovery mnemonic down: it is
shown once and is the only way back in if the wallet file is lost.

It is a testnet convenience wallet: it has no password you choose yet,
so anyone who can read this device's files could use it. Do not put
anything of real value in it. Importing a phrase replaces the current
app wallet, but the old wallet folder is moved to a timestamped backup
first, never deleted. If setup was interrupted, **Use app wallet**
offers **Finish wallet setup** instead of starting over.

## Paying the fee: the faucet

Whichever wallet you use, a brand-new registrar account starts empty.
**Claim faucet top-up** in the header asks the faucet service for a
small balance, enough for the first registration fee: one claim per
account per day, only while the balance is low.`
    },
    "hosting": {
        title: "Fetching regions to your node",
        body: `# Fetching regions to your node

The Fetch tab pulls map data from Geofabrik onto your machine and into
your storage node. Three steps: connect, pick, fetch.

**This is not yet "on Logos".** Fetching puts verified bytes on your
device and your storage node under their content ID — the chain learns
about them only when a registration transaction is signed and submitted
(see Registering regions on-chain).

## Connect

Connect Wallez at the top and the registrar fills itself from your
wallet account. Anchoring a fetched region then asks Wallez to approve
the registration; without Wallez, the embedded app wallet signs it.

Storage is detected automatically: your local Logos Storage node when
it answers, otherwise the public read-only node for downloads. Hosting
stores bytes on your own node, so fetching to host still needs it
running. The status line under the header says which storage answered.

- **Registrar** — your account ID (64 hex characters), filled from
  Wallez, from the built-in app wallet, or pasted by hand.
- **Cache dir** — where downloaded files stay on disk, so re-fetching and
  verifying skip the network.
- **Advanced settings** — storage, public-node, faucet, and Geofabrik
  endpoints. Most people never need them.

A new registrar account can claim a faucet top-up (button under the
header) for its first registration fee: one claim per account per day,
only while the balance is low.

## Pick regions

"Select regions" opens the full region set with a search box and each
region's current download size. Selected regions pin as chips with an
× to remove. The set is frozen at 72 regions — countries plus the US
states.

## The three fetch actions

Each button fetches regions one at a time, so the tasks panel shows
per-region progress (download bytes, then store bytes):

- **Fetch selected** — exactly the pinned regions.
- **Fetch all except selected** — the rest of the set.
- **Fetch all** — every region your node does not have yet.

Fetching one region means: download from Geofabrik, verify the bytes
against Geofabrik's published MD5, store them in Logos Storage, and
record the snapshot in the local catalog.

## What "fetched" means for your node

After a region fetches, your storage node holds that region's bytes under
their CID. Anyone who knows the CID (from the registry, or from you) can
fetch them from your node. Your cache dir keeps the original file so a
re-verify or re-store never re-downloads. The region counts as registered
on-chain only after the wallet-signed registration transaction goes
through.`

},
    "fetching": {
        title: "Restoring registered snapshots",
        body: `# Restoring registered snapshots

The Consumer tab is the reader's side: get a region's map data into your
local catalog, verified.

## Pick a region

"Select region" opens the same region list as the Fetch tab — one choice,
not a basket. Your pick pins as a chip showing the region and its
download size.

## CID and MD5 auto-fill

The moment you pick a region, the app reads its registry entry from the
chain and fills in the two values a fetch needs:

- **CID** — the storage address of the region's bytes.
- **MD5** — the registered checksum.

The caption under the fields says where things stand: "from registry ✓"
when both filled, "not on the registry yet — nothing to fetch" when the
region has no registration, and "registry unreachable — enter manually"
when the chain read failed (the fields stay editable so you can paste
values from a friend or from \`osm lookup\` output).

## Restore + import

The button downloads the bytes from Logos Storage, checks them against
the registered MD5, and imports the region into your local catalog. A
checksum mismatch stops the import — you never get unverified data.

## Import a local PBF

Already have the file on disk (from Geofabrik directly, or a copy)?
Pick the region and point at the file. "Use cached file" appears when
that region's fetched copy already sits in your cache dir — one click
fills the path. **Import (validate + catalog)** checks the file's
structure and catalogs it. **Verify + store + register tx** additionally
checks it against Geofabrik's published MD5, stores it in Logos Storage,
and prints the registration transaction for your wallet to sign.

## Update check

Pick a region and check whether Geofabrik has published a newer snapshot
than the one in your catalog: "up to date", "update available", or "not
imported" (with the currently published version, so you can fetch it).`

},
    "register-onchain": {
        title: "Registering regions on-chain (CLI)",
        body: `# Registering regions on-chain (CLI)

The app builds registration transactions; the CLI is the full workflow,
including the setup steps that happen once per deployment. Every command
prints a transaction as JSON — your wallet signs and submits it.

## Prerequisites

- The \`osm\` binary built from this repository (cargo build -p
  logos-osm-cli).
- A wallet that can sign and submit LEZ transactions. Install and set up
  the LEZ wallet — see the official guide:
  https://docs.logos.co/lez/get-started/run-lez-wallet-via-cli (CLI) or
  https://docs.logos.co/lez/get-started/run-lez-wallet-app-initiate-native-token-transfers (Basecamp app).
- A Logos Storage node reachable at a URL (\`--storage-url\`).

## A funded account

Every chain write costs fees, and the testnet has no faucet you can
call. Accounts with tokens exist from the network's genesis — the
testnet publishes those genesis accounts and their keys, which makes
the published genesis account the dev faucet: send yourself tokens from
it, exactly like the LEZ tutorial's "fund the account you just created
from a genesis-funded devnet account" step.

## Deploying the program

The registry is a guest program. Deploying it is a sequence of
fee-bearing transactions, so the payer must be the funded account.
The deployment returns the program's new address (base58) — that
address is how everything else finds the program:

    osm --program-account <base58-from-the-deploy> ...

(Or set OSM_PROGRAM_ACCOUNT.) The bytecode's image id
(c272ec3c…98e79) is only its build fingerprint; the account address is
the live handle.

## Init, once

Bind the registry's owner (a provenance label; registration itself
stays open to anyone):

    osm init --owner <64-hex>

Prints the Init transaction JSON for the wallet.

## Fetch regions

Registration files what you actually stored, so fetch first:

    osm host germany --registrar <64-hex>
    osm host-bulk --regions germany,france,denmark

Each fetch downloads, verifies against Geofabrik's MD5, stores in Logos
Storage, and catalogs the snapshot locally.

## Register

One region (from the local catalog) or up to 24 per transaction:

    osm register germany --registrar <64-hex>
    osm register-bulk --regions germany,france --registrar <64-hex>

## Verify

Read back what the chain now records — needs no wallet:

    osm lookup --region germany
    osm lookup --parent us
    osm lookup --cid <cid>

Each prints the region's entry: every mirror with its registrar, CID,
MD5, version, and timestamp. When your region shows three or more
distinct registrars, the adoption bar is met.`
    }
};

// The doc list order the Guide tab renders.
const order = ["how-it-works", "wallet", "hosting", "fetching", "register-onchain"];

function doc(id) {
    return docs[id] || null
}

function list() {
    return order.map(id => ({ id: id, title: docs[id].title }))
}
