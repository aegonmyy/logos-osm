// Pure journey logic for the Basecamp app: registrar fill, anchoring
// chunks, plain errors, and the one status line. Kept free of QML
// objects so the same file runs headlessly under node
// (tests/qml/journey.test.mjs) and inside Basecamp as a pragma library.

.pragma library

// "Public/<base58>" (or a bare base58 id) -> 64-char hex, the form the
// registrar field and the core expect. Returns "" for anything that is
// not a 32-byte base58 account id.
function base58ToHex(addr) {
    var s = String(addr || "").trim();
    var slash = s.indexOf("/");
    if (slash !== -1) s = s.substring(slash + 1);
    if (!s.length) return "";
    var alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    var bytes = [0];
    for (var i = 0; i < s.length; i++) {
        var v = alphabet.indexOf(s[i]);
        if (v === -1) return "";
        var carry = v;
        for (var j = 0; j < bytes.length; j++) {
            carry += bytes[j] * 58;
            bytes[j] = carry & 0xff;
            carry >>= 8;
        }
        while (carry > 0) {
            bytes.push(carry & 0xff);
            carry >>= 8;
        }
    }
    var leading = 0;
    while (leading < s.length && s[leading] === "1") leading++;
    while (bytes.length > 1 && bytes[bytes.length - 1] === 0) bytes.pop();
    var out = [];
    for (var k = 0; k < leading; k++) out.push(0);
    for (var m = bytes.length - 1; m >= 0; m--) out.push(bytes[m]);
    if (out.length !== 32) return "";
    return out.map(function (b) {
        return (b < 16 ? "0" : "") + b.toString(16);
    }).join("");
}

// Anchoring chunks: the registry batch cap is 24 regions per
// transaction, and Wallez shows one approval at a time, so the queue
// is chunks of at most 24 in fetch order.
function chunkRegions(regions, cap) {
    var size = cap && cap > 0 ? cap : 24;
    var chunks = [];
    for (var i = 0; i < regions.length; i += size)
        chunks.push(regions.slice(i, i + size));
    return chunks;
}

// Which anchoring path a chunk takes: Wallez approval when connected,
// the embedded app wallet otherwise. A malformed registrar stops both.
function anchorPath(walletConnected, registrarHex) {
    if (!/^[0-9a-fA-F]{64}$/.test(String(registrarHex || "").trim()))
        return "needs-registrar";
    return walletConnected ? "wallez" : "embedded";
}

// Plain-language errors: map known opaque failures to one sentence
// with a next step; pass readable errors through unchanged.
function plainError(err) {
    var e = String(err || "");
    if (!e.length) return "Something went wrong. Try again.";
    if (e.indexOf("not in the local catalog") !== -1)
        return "That region is not fetched on this machine yet. Fetch it first, then anchor it.";
    if (e.indexOf("No local Logos Storage node") !== -1)
        return "No local Logos Storage node is answering. Start Logos Storage in Basecamp, then try again.";
    if (e.indexOf("insufficient") !== -1 || e.indexOf("Insufficient") !== -1)
        return "The registrar account does not have enough balance for the fee. Claim a faucet top-up, then try again.";
    if (e.indexOf("rejected") !== -1 || e.indexOf("Rejected") !== -1)
        return "The wallet rejected the request. Nothing was submitted.";
    if (e.indexOf("already running") !== -1)
        return "Another fetch or restore is already running. Wait for it to finish.";
    if (e.indexOf("e_wallet_core") !== -1 || e.indexOf("not available") !== -1
            || e.toLowerCase().indexOf("module not found") !== -1
            || e.toLowerCase().indexOf("no such module") !== -1)
        return "Wallez is not installed. Add the Evice catalog in Basecamp (Settings, Package Repositories: raw.githubusercontent.com/evice-labs/evice-catalog/main/logos-repo.json), install Wallez Module and Wallez, unlock it, then connect again. Or use the built-in app wallet below - no install needed.";
    if (e.indexOf("locked") !== -1 || e.indexOf("Locked") !== -1)
        return "Wallez is locked. Unlock it in the Wallez app, then connect again.";
    if (e.indexOf("not initialized") !== -1 || e.indexOf("Null engine") !== -1)
        return "Wallez is not set up yet. Open the Wallez app and finish its setup, then connect again.";
    return e;
}

// The one status line: anchoring progress first, then the latest
// event, then wallet + storage.
function statusLine(anchorStatus, transientStatus, walletText, storageMessage) {
    if (anchorStatus && anchorStatus.length) return anchorStatus;
    if (transientStatus && transientStatus.length) return transientStatus;
    var parts = [walletText];
    if (storageMessage && storageMessage.length) parts.push(storageMessage);
    return parts.join("  ·  ");
}

// Node test harness export; ignored by the QML engine.
if (typeof module !== "undefined" && module.exports) {
    module.exports = {
        base58ToHex: base58ToHex,
        chunkRegions: chunkRegions,
        anchorPath: anchorPath,
        plainError: plainError,
        statusLine: statusLine
    };
}
