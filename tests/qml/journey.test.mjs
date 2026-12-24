// Headless journey tests for the Basecamp app logic: connect state
// (registrar fill), anchoring path + envelope chunking, plain errors,
// and the one status line. Run: node tests/qml/journey.test.mjs
// The QML GUI click-through itself remains a manual Basecamp test.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import assert from "node:assert/strict";

const source = readFileSync(
  new URL("../../app/src/qml/JourneyLogic.js", import.meta.url),
  "utf8"
).replace(/^\.pragma library$/m, "");
const moduleShim = { exports: {} };
new Function("module", source)(moduleShim);
const logic = moduleShim.exports;

// Registrar fill: the deployed registry program account, base58 -> hex,
// with and without the Public/ prefix Wallez shows.
assert.equal(
  logic.base58ToHex("Public/GUeHm9sxNucLvddwe8nbbbuzG6ZTyGkyhVFhykGmFaz3"),
  "e5f426063b8c8092fecb95f6459cbe728df5879574245bcca252cb1ce5842ca0"
);
assert.equal(
  logic.base58ToHex("GJv2WVZARxHgv7ivuRsppmtTLQmeYoVbMs3h7RdkvcVc"),
  "e3762264a88c01d6c55edb753653bfe54a609b089937779152143ba503c6b1df"
);
assert.equal(logic.base58ToHex(""), "");
assert.equal(logic.base58ToHex("Public/not-base58!"), "");
assert.equal(logic.base58ToHex("abc"), "");

// Anchoring path: connected -> Wallez, disconnected -> embedded
// wallet, malformed registrar -> stop with a plain instruction.
const registrar = "ab".repeat(32);
assert.equal(logic.anchorPath(true, registrar), "wallez");
assert.equal(logic.anchorPath(false, registrar), "embedded");
assert.equal(logic.anchorPath(true, ""), "needs-registrar");
assert.equal(logic.anchorPath(false, "xyz"), "needs-registrar");

// Batch chunking at the registry cap.
const regions = Array.from({ length: 50 }, (_, i) => `region-${i}`);
const chunks = logic.chunkRegions(regions);
assert.deepEqual(chunks.map((c) => c.length), [24, 24, 2]);
assert.deepEqual(logic.chunkRegions(["nigeria"]), [["nigeria"]]);
assert.deepEqual(logic.chunkRegions([]), []);

// Plain errors: known opaque failures become one actionable sentence;
// readable errors pass through.
assert.match(logic.plainError("germany is not in the local catalog (host it first)"), /Fetch it first/);
assert.match(logic.plainError("InsufficientFundsError"), /faucet top-up/);
assert.match(logic.plainError("user rejected"), /Nothing was submitted/);
assert.match(logic.plainError("e_wallet_core not available"), /Wallez is not installed/);
assert.match(logic.plainError("module not found: e_wallet_core"), /Evice catalog/);
assert.match(logic.plainError("Module not found"), /built-in app wallet/);
assert.equal(logic.plainError("The faucet is low on funds right now."), "The faucet is low on funds right now.");
assert.match(logic.plainError(""), /Try again/);

// Wallez availability: the module answering at all (even locked /
// not set up) is available; only a transport failure is absent; an
// empty answer is unknown and the caller retries or times out.
assert.equal(logic.wallezAvailability(true), "available");
assert.equal(logic.wallezAvailability(false), "available");
assert.equal(logic.wallezAvailability("true"), "available");
assert.equal(logic.wallezAvailability("false"), "available");
assert.equal(logic.wallezAvailability('{"ok":true,"result":false}'), "available");
assert.equal(logic.wallezAvailability({ ok: false, error: "Wallet is locked" }), "available");
assert.equal(logic.wallezAvailability("Wallez is not initialized yet"), "available");
assert.equal(logic.wallezAvailability('{"error":"Invalid response"}'), "unavailable");
assert.equal(logic.wallezAvailability("Host module 'e_wallet_core' is not available"), "unavailable");
assert.equal(logic.wallezAvailability("module not found: e_wallet_core"), "unavailable");
assert.equal(logic.wallezAvailability(""), "unknown");
assert.equal(logic.wallezAvailability(null), "unknown");
assert.equal(logic.wallezAvailability(undefined), "unknown");
assert.match(logic.wallezInstallGuidance(), /Evice catalog/);
assert.match(logic.wallezInstallGuidance(), /built-in app wallet/);

// One status line: anchoring beats transient beats wallet+storage.
assert.equal(
  logic.statusLine("Approve in Wallez...", "claimed", "Connected", "Storage: local"),
  "Approve in Wallez..."
);
assert.equal(logic.statusLine("", "Sent 10000000 units", "Connected", "Storage: local"), "Sent 10000000 units");
assert.equal(
  logic.statusLine("", "", "Connected: Public/abc", "Storage: your local node is answering."),
  "Connected: Public/abc  ·  Storage: your local node is answering."
);
assert.equal(logic.statusLine("", "", "Not connected", ""), "Not connected");

// Main.qml actually wires the journey: propose + poll + verify,
// embedded fallback, faucet claim, storage detection, advanced fields.
const main = readFileSync(new URL("../../app/src/qml/Main.qml", import.meta.url), "utf8");
for (const needle of [
  "wallet.proposePubTx(env.mentions, env.calldata_hex",
  "wallet.getRequestStatus(cur.requestId",
  "root.verifyAnchor(cur.regions",
  '"sign_tx", { regions: regions.join(",")',
  '"faucet_claim"',
  '"storage_status"',
  "publicStorageUrl",
  "faucetUrl",
  "showAdvanced",
  "statusLineText",
  'import "JourneyLogic.js" as Journey'
]) {
  assert.ok(main.includes(needle), `Main.qml is missing: ${needle}`);
}
// Smooth-clean UI wiring: header logo, sliding tab indicator,
// progress, chips, segmented region controls, banner, mirror counts.
for (const needle of [
  'source: "logo.png"',
  "tabIndicator",
  "component ProgressTrack",
  "component RegionChip",
  "component SegBtn",
  "component Banner",
  "component GButton",
  "model.mirrors",
  "model.registrars",
  "Step 1 of 3",
  "Step 3 of 3",
  "Use app wallet",
  "Wallez not installed",
  "How to install",
  "probeWallez",
  "wallezAvailable",
  "wallezInstallPopup",
]) {
  assert.ok(main.includes(needle), `Main.qml is missing UI wiring: ${needle}`);
}
// No kit-blue, no dimmed-yellow disabled hacks: disabled states are
// styled in the button components themselves.
assert.ok(!main.includes("0E76FA"), "kit default blue remains");
assert.ok(!main.includes("opacity: enabled ?"), "opacity disabled hack remains");

assert.ok(!main.includes("still uses the app wallet"), "stale signing note remains");
assert.ok(!main.includes("osm register "), "CLI command card remains");

console.log("qml journey tests passed");
