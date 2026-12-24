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

// Wallez availability from one probe of e_wallet_core.isInitialized.
// The module answering at all -- true, false, locked, not set up --
// means it is installed; only a transport failure (the host's
// universal "Invalid response", a not-found error, a throw) means it
// is absent. An empty answer proves nothing yet: "unknown", and the
// caller retries / times out into unavailable.
function wallezAvailability(raw) {
    if (raw === true || raw === false) return "available";
    if (typeof raw === "number") return "available";
    if (raw === null || raw === undefined) return "unknown";
    if (typeof raw === "object") {
        if (raw.error) return wallezAvailability(String(raw.error));
        return "available";
    }
    var e = String(raw).trim();
    if (!e.length) return "unknown";
    if (e === "true" || e === "false") return "available";
    if (e.charAt(0) === "{" || e.charAt(0) === "[") {
        try {
            var parsed = JSON.parse(e);
            if (parsed && parsed.error) return wallezAvailability(String(parsed.error));
            return "available";
        } catch (err) { /* not JSON: fall through to the string checks */ }
    }
    var lower = e.toLowerCase();
    if (lower.indexOf("invalid response") !== -1
            || lower.indexOf("e_wallet_core") !== -1
            || lower.indexOf("not available") !== -1
            || lower.indexOf("module not found") !== -1
            || lower.indexOf("no such module") !== -1
            || lower.indexOf("not installed") !== -1)
        return "unavailable";
    // Any other answer came from the module itself (locked, not
    // initialized, ...): it is there, it just needs attention.
    return "available";
}

// The one install-guidance sentence: header tooltip, guidance popup,
// and the plain-error mapping all say the same thing.
function wallezInstallGuidance() {
    return "Wallez is not installed. It is offered as an optional package when installing this app from the logos-osm catalog, no extra catalog needed: reinstall or update osm_app in Package Manager and keep Wallez Module checked, then unlock Wallez and connect again. On Windows and Linux ARM there is no Wallez build yet. Or use the built-in app wallet below - no install needed.";
}

// Plain-language errors: map known opaque failures to one sentence
// with a next step; pass readable errors through unchanged.
function plainError(err) {
    var e = String(err || "");
    if (!e.length) return "Something went wrong. Try again.";
    // App-wallet failures: one sentence with the next step, never an
    // internal operation name or a developer command.
    if (e.indexOf("cargo run") !== -1 || e.indexOf("fund_wallet") !== -1)
        return "Wallet created. Its account starts empty: claim a faucet top-up from the header before your first registration.";
    if (e.indexOf("already exists") !== -1 && e.indexOf("wallet") !== -1)
        return "An app wallet already exists on this device. Use Show my wallet to see its account, or import a recovery phrase to replace it (the current wallet is backed up first).";
    if (e.indexOf("no 'primary' account") !== -1 || e.indexOf("needs_primary") !== -1)
        return "Your app wallet exists, but setup is not finished. Choose Finish wallet setup to create its primary account.";
    if (e.indexOf("Another wallet operation") !== -1)
        return "Another wallet operation is already running. Wait for it to finish, then try again.";
    if (e.indexOf("Could not open the app wallet") !== -1
            || e.indexOf("Wrong password") !== -1
            || e.indexOf("storage file is corrupted") !== -1
            || e.indexOf("parsing wallet storage") !== -1
            || e.indexOf("reading wallet storage") !== -1)
        return "Could not open the app wallet on this device. Import your recovery phrase to restore it; importing backs up the current wallet first.";
    if (e.indexOf("No app wallet on this device") !== -1
            || e.indexOf("no wallet at") !== -1)
        return "No app wallet on this device yet. Generate a new one or import a recovery phrase first.";
    if (e.indexOf("recovery phrase is not valid") !== -1
            || e.indexOf("invalid mnemonic") !== -1)
        return "That recovery phrase is not valid. Check the words and their order, then try again.";
    if (e.indexOf("post-create sync") !== -1 || e.indexOf("wallet sync") !== -1
            || e.indexOf("could not sync") !== -1)
        return "The app wallet could not sync with the testnet. Your wallet and account are saved on this device; anchoring will sync again.";
    if (e.indexOf("osm not open") !== -1)
        return "The app is still starting. Wait a moment, then try again.";
    if (e.indexOf("program_account_hex") !== -1)
        return "The registry program is not configured in this app build yet, so anchoring cannot start.";
    if (e.indexOf("not in the local catalog") !== -1)
        return "That region is not fetched on this machine yet. Fetch it first, then anchor it.";
    if (e.indexOf("No local Logos Storage node") !== -1)
        return "No local Logos Storage node is answering. Start Logos Storage in Basecamp, then try again.";
    if (e.indexOf("insufficient") !== -1 || e.indexOf("Insufficient") !== -1)
        return "The registrar account does not have enough balance for the fee. Claim a faucet top-up, then try again.";
    if (e.indexOf("rejected") !== -1 || e.indexOf("Rejected") !== -1)
        return "The wallet rejected the request. Nothing was submitted.";
    if (e.indexOf("already running") !== -1)
        return "Another operation is already running. Wait for it to finish, then try again.";
    if (e.indexOf("e_wallet_core") !== -1 || e.indexOf("not available") !== -1
            || e.toLowerCase().indexOf("module not found") !== -1
            || e.toLowerCase().indexOf("no such module") !== -1)
        return wallezInstallGuidance();
    if (e.indexOf("locked") !== -1 || e.indexOf("Locked") !== -1)
        return "Wallez is locked. Unlock it in the Wallez app, then connect again.";
    if (e.indexOf("not initialized") !== -1 || e.indexOf("Null engine") !== -1)
        return "Wallez is not set up yet. Open the Wallez app and finish its setup, then connect again.";
    // Scrub internal operation names out of anything that slips past
    // the mappings above; user copy names actions, not core ops.
    return e.replace(/wallet_ensure_primary/g, "finish wallet setup")
            .replace(/wallet_create/g, "generate wallet")
            .replace(/wallet_import/g, "import wallet")
            .replace(/wallet_status/g, "show wallet")
            .replace(/sign_tx/g, "anchor")
            .replace(/job_status/g, "check progress");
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
        wallezAvailability: wallezAvailability,
        wallezInstallGuidance: wallezInstallGuidance,
        statusLine: statusLine
    };
}
