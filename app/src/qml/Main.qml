import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// The bundled guide documents (markdown as string constants). Lives in
// guide/GuideDocs.js next to this file — the module builder packages the
// whole qml tree, so it ships inside the .lgx (see the Guide tab).
import "guide/GuideDocs.js" as GuideDocs
import "JourneyLogic.js" as Journey

// WallezKit (evice-labs/e-wallet-kit), bundled into the .lgx next to
// this file by the flake: the wallet connector for Basecamp dApps.
import "WallezKit"

/*
 * OpenStreetMap on Logos — data-distribution control panel.
 *
 * Styled to the logos.co identity (tokens taken from the live site):
 * a dark green canvas, off-white ink, one yellow accent used with
 * discipline, tan/teal/light-blue supporting tones, serif section
 * headings, sans UI text, and mono for every machine value.
 *
 * The backend contract is unchanged: logos.module("osm_app") and
 * invokeOp(op, argsJson) exactly as before.
 */

Item {
    id: root

    // ---- Design tokens ----------------------------------------------------
    // One token set for the whole surface: palette, surface layers,
    // spacing, radius, type scale, and motion. Components below read
    // only these; raw hex/alpha values belong here, not in delegates.
    // Palette: the logos.co identity (canvas/ink/accent/tan) with quiet
    // supporting tones. Contrast on cCanvas: ink 14.6:1, accent 11.1:1,
    // tan 11.9:1, muted 7.5:1, faint 5.0:1, tealText 6.3:1, good 6.9:1,
    // warn 6.6:1, badText 5.7:1 — body text stays above WCAG AA 4.5:1.
    readonly property color cCanvas:   "#152521"   // brand dark green - the canvas
    readonly property color cInk:      "#f5f5ef"   // brand off-white - primary text
    readonly property color cAccent:   "#ffd328"   // brand yellow - the one accent
    readonly property color cAccentHi: "#ffdc52"   // accent hover
    readonly property color cAccentLo: "#e0bd20"   // accent pressed
    readonly property color cOnAccent: "#152521"   // text on the accent
    readonly property color cTan:      "#e2e0c9"   // accent tan - machine values
    readonly property color cTeal:     "#5f797c"   // steel teal - borders, fills
    readonly property color cTealText: "#8fa8ab"   // teal lifted for small text
    readonly property color cInfo:     "#c6ebf7"   // light blue - info
    readonly property color cInfoHi:   "#e4f6fd"   // brighter info
    readonly property color cBrown:    "#a18863"   // brown - read-failed status
    readonly property color cWarn:     "#c9a23f"   // amber - fixable wrong
    readonly property color cGood:     "#8fb573"   // soft green - confirmed
    readonly property color cBad:      "#c0654e"   // soft red - fills/dots
    readonly property color cBadText:  "#d08a72"   // soft red lifted for text

    // Surface layers, darkest to lightest: inset (console/inputs) <
    // canvas < surface (cards) < surfaceHi (hover/raised) < overlay.
    readonly property color cConsole:  "#0b1512"   // inset - output console
    readonly property color cSurface:  "#1a2c27"   // card surface
    readonly property color cSurfaceHi:"#21362f"   // raised / hover surface
    readonly property color cCard:     cSurface    // alias (wallet popup)
    readonly property color cPanel:    Qt.rgba(0.886, 0.878, 0.788, 0.05)  // tan 5% panels
    readonly property color cPanelHi:  Qt.rgba(0.886, 0.878, 0.788, 0.10)  // tan 10% hover
    readonly property color cInput:    Qt.rgba(0, 0, 0, 0.28)              // input well
    readonly property color cInputRo:  Qt.rgba(0, 0, 0, 0.16)              // read-only well

    // Borders and text hierarchy.
    readonly property color cHair:     Qt.rgba(0.961, 0.961, 0.941, 0.14)  // hairline
    readonly property color cHairSoft: Qt.rgba(0.961, 0.961, 0.941, 0.07)  // softer hairline
    readonly property color cBorder:   Qt.rgba(0.961, 0.961, 0.941, 0.24)  // control border
    readonly property color cFocus:    cAccent                              // focus ring
    readonly property color cMuted:    Qt.rgba(0.961, 0.961, 0.941, 0.68)  // secondary text
    readonly property color cFaint:    Qt.rgba(0.961, 0.961, 0.941, 0.52)  // tertiary text
    readonly property color cDisabled: Qt.rgba(0.961, 0.961, 0.941, 0.38)  // disabled text

    // Spacing (4px grid), radius, type, motion, hit targets.
    readonly property int sp1: 4
    readonly property int sp2: 8
    readonly property int sp3: 12
    readonly property int sp4: 16
    readonly property int sp5: 20
    readonly property int sp6: 24
    readonly property int sp8: 32
    readonly property int rSm: 6
    readonly property int rMd: 10
    readonly property int rLg: 14
    readonly property int rPill: 999
    readonly property int tCaption: 11
    readonly property int tSmall: 12
    readonly property int tBody: 13
    readonly property int tBodyLg: 14
    readonly property int tTitle: 19
    readonly property int tDisplay: 28
    readonly property int motionFast: 150   // hover/press/color
    readonly property int motionMed: 220    // tab indicator, expand, modal
    readonly property int hit: 40           // minimum control height

    // ---- Typography -------------------------------------------------------
    // Public Sans (UI text), Fira Mono (machine values: hex ids, CIDs, MD5s,
    // URLs, JSON), and a serif for headings — the site's own rhythm. The
    // faces load from the app's own qml dir; if they cannot be resolved the
    // system equivalents take over.
    FontLoader { id: sansLoader; source: "fonts/PublicSans.ttf" }
    FontLoader { id: monoLoader; source: "fonts/FiraMono.ttf" }
    readonly property string fSans:  sansLoader.status === FontLoader.Ready ? sansLoader.name : "DejaVu Sans"
    readonly property string fMono:  monoLoader.status === FontLoader.Ready ? monoLoader.name : "DejaVu Sans Mono"
    readonly property string fSerif: "Liberation Serif"   // Georgia / Times New Roman stand-in

    // ---- Backend ---------------------------------------------------------
    // The OsmApp replica (RemoteObjects). Its invokeOp(name, argsJson)
    // forwards to the core osm module, which dlopens liblogos_osm.so and
    // runs the Rust SDK.
    readonly property var    bk:          logos.module("osm_app")
    readonly property string osmVersion:  bk ? bk.osmVersion : ""
    readonly property string lastErr:     bk ? bk.lastErr    : ""

    property int currentTab: 0

    // ---- Wallez wallet connection ---------------------------------------
    // The connected Wallez account is the registrar: its hex form fills
    // the REGISTRAR field and persists through the same save round-trip
    // as a hand-pasted value. Anchoring proposes the core-built
    // transaction to Wallez (proposePubTx) for approval; when Wallez is
    // not connected, the embedded app wallet signs the same transaction
    // through the core's sign_tx op.
    readonly property bool walletConnected: wallet.isConnected
    readonly property string walletAddress: wallet.activeAddress
    readonly property string walletRegistrarHex: root.base58ToHex(wallet.activeAddress)
    readonly property string walletStatusText: {
        if (wallet.isConnected)
            return "Connected: " + root.shortAddress(wallet.activeAddress)
        if (wallet.isConnecting)
            return "Connecting to Wallez..."
        if (root.wallezState === "unavailable")
            return "Wallez not installed. Use the built-in app wallet, or install Wallez from Package Manager (How to install, above)."
        if (root.wallezState === "checking")
            return "Checking for Wallez... The built-in app wallet works either way."
        if (wallet.lastError && wallet.lastError.length)
            return root.plainWalletError(wallet.lastError)
        return "Not connected. Connect Wallez (needs the Wallez app unlocked), or use the built-in app wallet - no install needed."
    }

    // Is the Wallez core module (e_wallet_core) there at all? It is an
    // optional dependency: on Windows and Linux ARM64 it is not
    // published, and on Linux/macOS it may simply not be installed.
    // Until the probe answers, the header must not show an active
    // Connect Wallez -- the app wallet is primary, and Connect only
    // lights up once the module has answered. "checking" |
    // "available" | "unavailable".
    property string wallezState: "checking"
    property int wallezProbeSeq: 0
    readonly property bool wallezAvailable:
        root.wallezState === "available" || wallet.isConnected || wallet.isConnecting

    function probeWallez() {
        if (wallet.isConnected || wallet.isConnecting) {
            root.wallezState = "available"
            return
        }
        if (typeof logos === "undefined"
                || (typeof logos.callModuleAsync !== "function"
                    && typeof logos.callModule !== "function")) {
            root.wallezState = "unavailable"
            return
        }
        const seq = ++root.wallezProbeSeq
        // A re-probe from unavailable keeps the unavailable label: the
        // header must not blink back to Checking every cycle.
        if (root.wallezState !== "available" && root.wallezState !== "unavailable")
            root.wallezState = "checking"
        wallezProbeTimeout.restart()
        const answer = function(raw) {
            if (seq !== root.wallezProbeSeq) return
            const state = Journey.wallezAvailability(raw)
            if (state !== "unknown") {
                root.wallezState = state
                wallezProbeTimeout.stop()
            }
        }
        try {
            // Async first: a synchronous call to an absent module can
            // block the UI thread for the host's full reply window.
            if (typeof logos.callModuleAsync === "function")
                logos.callModuleAsync("e_wallet_core", "isInitialized", [], answer)
            else
                answer(logos.callModule("e_wallet_core", "isInitialized", []))
        } catch (e) {
            if (seq === root.wallezProbeSeq) {
                root.wallezState = "unavailable"
                wallezProbeTimeout.stop()
            }
        }
    }

    function shortAddress(addr) {
        const a = String(addr || "")
        return a.length > 22 ? a.substring(0, 14) + "..." + a.substring(a.length - 6) : a
    }

    // Provider errors are already mostly plain language; map the
    // host-missing case (Wallez not installed / not in Basecamp) to a
    // sentence a first-time user can act on.
    function plainWalletError(err) { return Journey.plainError(err) }

    // "Public/<base58>" (or a bare base58 id) -> 64-char hex, the form
    // the registrar field and the core expect. Returns "" for anything
    // that is not a 32-byte base58 account id.
    function base58ToHex(addr) { return Journey.base58ToHex(addr) }

    // Fill + persist the registrar from the connected account. The save
    // re-fires `open`, whose result seeds the fields back; the open
    // handler re-applies the connected registrar after seeding so a
    // stale saved value never wins over the live connection.
    function applyWalletRegistrar() {
        const hex = root.walletRegistrarHex
        if (!hex.length || registrar.text.trim() === hex) return
        registrar.text = hex
        root.saveConnectFields()
    }

    // ---- Async op dispatch ----------------------------------------------
    // `bk` is a Qt RemoteObjects DYNAMIC replica: a QML method call on it
    // fires the op and returns a default value immediately — the real result
    // comes back as the `lastResult` PROPERTY (the plugin sets it before
    // returning, and property sync is the channel that works). So: call()
    // fires the op and records what we asked for; the Connections block
    // below parses lastResult when it changes and routes it.
    property string pendingOp: ""
    // Region picker state: the frozen set with live sizes (fetched after
    // startup), the picker's selection, and the locally fetched set (from the
    // catalog op) for the ever-valid "fetch all".
    property var    regionList: []          // [{path, name, level}]
    property var    regionSizes: ({})       // {path: bytes}
    property bool   sizesLoading: false
    property var    selectedRegions: []     // [path]
    property var    hostedRegions: []       // [path] from the catalog
    // Full catalog records (region, version, cid, md5, path) from the last
    // `catalog` result — the local `path` is what "use cached file" fills.
    property var    catalogRecords: []
    property string discoverState: "pending"   // pending | ok | error
    property int    regionsAvailable: 0
    property int    regionsTotal: 72
    property string discoverError: ""

    // On-chain registration statuses (Regions tab): merged map
    // {region: {registered, latest, cid, error?}} from `lookup_bulk` and the
    // state-file cache the open result seeds. Registered-first sort + the
    // All/Registered/Not filter render from this.
    property var    regionStatuses: ({})
    property string regionFilter: "all"     // all | registered | not
    property string regionSearch: ""        // Regions tab free-text filter (path/name substring)
    property string regionSort: "registered" // registered | name | size

    // Storage reachability, from the open result: unknown | ok | fail.
    // Drives the dot next to the STORAGE label in Host §01.
    property string storageReach: "unknown"
    // One plain status line under the header: wallet, storage, faucet,
    // and anchoring all report through it instead of scattering
    // messages across sections. `transientStatus` is the latest event
    // (claim, anchor step); the line falls back to wallet + storage.
    property string storageMessage: ""
    property string transientStatus: ""
    property bool showAdvanced: false
    readonly property string statusLineText: Journey.statusLine(
        root.anchorStatus, root.transientStatus,
        root.walletStatusText, root.storageMessage)

    // Anchoring queue: chunks of at most 24 regions (the registry batch
    // cap), one chunk at a time because Wallez shows one approval modal
    // at a time. anchorCurrent: {regions, stage, requestId, polls} with
    // stage building | proposing | polling | signing | verifying.
    property var anchorQueue: []
    property var anchorCurrent: null
    property string anchorStatus: ""
    property var anchorVerifyRegions: []

    // Plain-language errors: core/wallet errors are mostly readable;
    // map the known opaque ones to a sentence with a next step.
    function plainError(err) { return Journey.plainError(err) }

    function setStatus(text) { root.transientStatus = text }

    // Start anchoring fetched regions: Wallez approval when connected,
    // embedded app wallet otherwise. One batch transaction per chunk.
    function startAnchoring(regions) {
        if (!regions || regions.length === 0 || root.anchorCurrent) return
        if (Journey.anchorPath(root.walletConnected, registrar.text.trim()) === "needs-registrar") {
            root.setStatus("Connect Wallez, use the app wallet, or set a registrar account first, then anchor.")
            return
        }
        root.anchorQueue = Journey.chunkRegions(regions, 24)
        root.nextAnchorChunk()
    }

    function nextAnchorChunk() {
        if (root.anchorQueue.length === 0) {
            root.anchorCurrent = null
            root.anchorStatus = ""
            return
        }
        const regions = root.anchorQueue[0]
        root.anchorQueue = root.anchorQueue.slice(1)
        const label = regions.length === 1 ? regions[0] : regions.length + " regions"
        if (root.walletConnected) {
            root.anchorCurrent = { regions: regions, stage: "building", requestId: "", polls: 0 }
            root.anchorStatus = "Building the registration for " + label + "..."
            if (regions.length === 1)
                root.call("register", { region: regions[0], registrar_hex: root.walletRegistrarHex })
            else
                root.call("register_bulk", { regions: regions.join(","), registrar_hex: root.walletRegistrarHex })
        } else {
            root.anchorCurrent = { regions: regions, stage: "signing", requestId: "", polls: 0 }
            root.anchorStatus = "Signing the registration for " + label + " with the app wallet..."
            root.call("sign_tx", { regions: regions.join(","), registrar_hex: registrar.text.trim(), job: true })
        }
    }

    // Hand the core-built envelope to Wallez and poll its decision.
    function proposeAnchor(tx, regions) {
        const label = regions.length === 1 ? regions[0] : regions.length + " regions"
        if (!tx || !tx.wallez) {
            root.finishAnchor(false, "The core did not return a transaction to approve. Update the osm module, then try again.")
            return
        }
        root.anchorCurrent = { regions: regions, stage: "proposing", requestId: "", polls: 0 }
        root.anchorStatus = "Approve the registration for " + label + " in Wallez..."
        const env = tx.wallez
        wallet.proposePubTx(env.mentions, env.calldata_hex, {
            rootIndex: env.root_index,
            payerId: root.walletAddress,
            description: env.description
        }, function(res) {
            if (!root.anchorCurrent) return
            if (res && res.ok && res.request_id) {
                root.anchorCurrent = { regions: regions, stage: "polling", requestId: res.request_id, polls: 0 }
                root.anchorStatus = "Waiting for Wallez approval for " + label + "..."
            } else {
                root.finishAnchor(false, root.plainError(res && res.error ? res.error : "Wallez did not accept the request."))
            }
        })
    }

    // Poll Wallez for the approval outcome (driven by the 1 Hz timer).
    function pollAnchor() {
        const cur = root.anchorCurrent
        if (!cur || cur.stage !== "polling") return
        if (cur.polls % 3 !== 0) { cur.polls++; return }
        cur.polls++
        if (cur.polls > 300) {
            root.finishAnchor(false, "Wallez approval timed out. Nothing was submitted; try anchoring again.")
            return
        }
        wallet.getRequestStatus(cur.requestId, function(res) {
            if (!root.anchorCurrent || root.anchorCurrent.requestId !== cur.requestId) return
            const status = res && res.status ? String(res.status) : ""
            if (status === "submitted" || status === "proof_ready") {
                root.verifyAnchor(cur.regions, res.tx_hash || "")
            } else if (status === "rejected" || status === "cancelled" || status === "canceled") {
                root.finishAnchor(false, "The registration was rejected in Wallez. Nothing was submitted.")
            } else if (res && res.ok === false && res.error) {
                root.finishAnchor(false, root.plainError(res.error))
            }
            // pending_approval and unknown states keep polling.
        })
    }

    // Submitted is not anchored until the registry reads back: verify by
    // lookup, then report. The lookup_bulk handler finalizes the line.
    function verifyAnchor(regions, txHash) {
        root.anchorCurrent = { regions: regions, stage: "verifying", requestId: "", polls: 0 }
        root.anchorVerifyRegions = regions.slice()
        root.anchorStatus = "Submitted. Checking the registry..."
        root.call("lookup_bulk", { regions: regions.join(",") })
    }

    function finishAnchor(ok, message) {
        root.anchorCurrent = null
        root.anchorQueue = []
        root.anchorVerifyRegions = []
        root.anchorStatus = ""
        root.setStatus(message)
    }

    // Consumer tab: one single-select region per section, its own picker.
    property string fetchRegion: ""
    property string importRegion: ""
    property string updateRegion: ""
    // The §01 auto-fill chain state: none | pending | ok | unregistered |
    // unreachable — drives the CID caption and field fills.
    property string fetchFillState: "none"
    // Correlation for the §01 auto-fill: the region whose lookup is in
    // flight (results arrive tagged only with the core op name "lookup").
    property string fetchLookupRegion: ""

    // Guide tab: the selected document id (see guide/GuideDocs.js).
    property string guideDoc: "how-it-works"

    // ---- Ongoing tasks (the tasks panel) ---------------------------------
    // Every call() registers a task; onOpResult resolves the oldest running
    // task whose op matches the result. Completed tasks are pruned to the
    // last ~8. Running rows tick off one shared 1 Hz counter (taskTick),
    // not per-row Timers.
    property var tasks: []            // [{id, op, label, args, startedAt, state, summary}]
    property int taskSeq: 0
    property int taskTick: 0          // 1 Hz heartbeat while anything runs
    property int runningTasks: root.tasks.filter(t => t.state === "running").length
    property int tasksErrorCount: root.tasks.filter(t => t.state === "error").length
    property string tasksChipText: {
        if (root.tasks.length === 0) return "idle"
        const parts = []
        if (root.runningTasks > 0) parts.push(root.runningTasks + " running")
        const done = root.tasks.length - root.runningTasks - root.tasksErrorCount
        if (done > 0) parts.push(done + " done")
        if (root.tasksErrorCount > 0)
            parts.push(root.tasksErrorCount + (root.tasksErrorCount > 1 ? " errors" : " error"))
        return parts.length > 0 ? parts.join(" · ") : "idle"
    }

    // The sequential host-loop driver (startHostRun / hostNext /
    // onHostResult): the three Host §02 buttons fire the single-region
    // `host` op one at a time instead of one host_bulk, so progress shows
    // per region. hostLoopActive also guards against a second run while one
    // is in flight (the transport drops ops fired concurrently).
    property bool hostLoopActive: false
    property var hostQueue: []          // [path] still to host this run
    property int hostTotal: 0           // queue length when the run started
    property int hostDoneCount: 0
    property int hostBytes: 0           // bytes stored so far this run
    property string hostCurrent: ""     // region whose host op is in flight
    property int hostTaskId: -1         // the grouped task's id
    property var hostRunRegions: []     // regions fetched this run (post-run registry check)
    property var hostRunCheck: []       // regions in the post-run lookup_bulk; reply finalizes the group row
    property var lastRunPending: []     // fetched-but-unregistered regions; drives the "Finish on-chain" card

    // Background jobs: long ops (host, fetch) outrun the RemoteObjects
    // result channel — anything past roughly a minute is silently dropped —
    // and while one runs, every op queued behind it starves. The core runs
    // them as jobs instead: the op returns a job id instantly, and this
    // side polls the cheap `job_status` op (milliseconds, always delivers).
    // jobPolls maps job_id -> {taskId, host} while a poll is outstanding.
    property var jobPolls: ({})
    // True while a wallet-mutating job runs (generate / import / finish
    // setup / anchor signing). The core refuses a second one; the popup
    // disables its buttons and shows progress while this is set, so a
    // click always gets feedback instead of silence.
    property bool walletBusy: false
    property string walletBusyText: ""
    // The job whose mnemonic is on screen, and the job whose mnemonic
    // the user already closed the popup on. A still-syncing create
    // keeps publishing its partial result; without this, reopening
    // the popup would resurrect a mnemonic cleared on close.
    property string walletMnemonicJobId: ""
    property string walletMnemonicDismissedJobId: ""
    function setWalletBusy(text) {
        root.walletBusy = true
        root.walletBusyText = text
    }
    function clearWalletBusy() {
        root.walletBusy = false
        root.walletBusyText = ""
    }
    // Fill + persist the registrar from the app wallet account (finish
    // setup and Save + use this wallet). A live Wallez connection wins.
    function fillRegistrarFromAppWallet(hex, persist) {
        const h = String(hex || "").trim()
        if (!/^[0-9a-fA-F]{64}$/.test(h) || root.walletConnected) return
        registrar.text = h
        registrar.showSaved()
        if (persist) root.saveConnectFields()
    }
    // True while any long job (host / fetch) is running. Long ops are
    // one-at-a-time by design: the host loop serializes regions, and a
    // second concurrent host/fetch is always an accidental double-fire
    // (double-click racing the enabled-binding update). The buttons bind
    // their `enabled` to this; the core also refuses a duplicate (see
    // op_host/op_fetch "already running" errors) as the last line of defense.
    readonly property bool longJobBusy: Object.keys(root.jobPolls).length > 0
    // A poll is "in flight" until its result lands — but the result channel
    // (the `lastResult` property sync) SILENTLY DROPS a value that is byte-
    // identical to the previous one (the generated setLastResult short-
    // circuits on equalStrings and never emits lastResultChanged). While a
    // job is running, every job_status reply is identical, so after the first
    // poll the second's result never reaches onJobStatus and the boolean
    // would stick true forever — killing the poll loop and leaving the task
    // "running" long after the job finished server-side.
    //
    // Track a deadline instead: if no result has re-armed us within a few
    // ticks, assume the reply was dropped/deduped and re-fire. The Rust side
    // also varies the running result (elapsed_secs) so the normal path still
    // delivers; the deadline is defense in depth against any dropped frame.
    property bool jobStatusInFlight: false
    property int jobStatusPollDeadline: 0   // taskTick at which to re-arm
    // Consecutive job_status polls that got no valid reply. A dead/crashed
    // osm module answers every invokeOp with "" (invokeRemoteMethod returns
    // null when the remote never replies), so lastResult stays empty,
    // onLastResultChanged never fires, and onJobStatus never runs — the
    // deadline re-arm keeps polling, but nothing ever resolves the row. Each
    // re-arm with no answer bumps this; once it crosses the threshold we
    // conclude the module is gone and surface the running tasks as errors
    // instead of leaving them "running" forever (the exact symptom a
    // module-host segfault produced: the task sat running 20+ min while the
    // process that would do the work was already dead).
    property int jobStatusMisses: 0
    readonly property int jobStatusMissLimit: 5   // ~15 s of an unresponsive module

    // Auto-init: open the SDK session on startup; discover follows once the
    // session is up. The Connect fields are read-only value displays until
    // the ✎ by each is clicked and the change saved — saving re-fires
    // `open`, which persists the whole form and re-seeds every field from
    // what the state file now holds (the round-trip IS the proof it saved).
    //
    // `withConfig` is false on the boot call: at startup we pass NO user
    // config so the values already saved to the state file are loaded (not
    // clobbered by the fields' placeholder defaults), and then the open
    // result seeds the fields. Only a user-driven save passes the edited
    // values back (guarded: empty strings never overwrite a saved value).
    function openArgs(withConfig) {
        const args = {
            // The registry this app talks to on the live LEZ testnet: the
            // OSM guest program deployed 2026-10-30. Always passed (app
            // identity, not a user-editable field).
            program_account_hex: "e5f426063b8c8092fecb95f6459cbe728df5879574245bcca252cb1ce5842ca0"
        }
        if (withConfig) {
            // Advanced endpoints: empty storage URL means auto-detect
            // (local node, else public read fallback); the faucet URL
            // defaults to the hosted faucet, clearing it disables the
            // faucet. Always sent so clearing a field clears the
            // saved value.
            args.storage_url = storageUrl.text.trim()
            args.public_storage_url = publicStorageUrl.text.trim()
            args.faucet_url = faucetUrl.text.trim()
            const g = geofabrikUrl.text.trim()
            if (g.length) args.geofabrik_url = g
            // The cache dir placeholder "osm-cache" lets the core resolve a
            // per-user path under the Logos data tree; only an explicit,
            // different value pins it. Same for the registrar: only a
            // well-formed 64-hex id persists (the field validates live).
            const cache = cacheDir.text.trim()
            if (cache.length && cache !== "osm-cache") args.cache_dir = cache
            const reg = registrar.text.trim()
            if (/^[0-9a-fA-F]{64}$/.test(reg)) args.registrar_hex = reg
        }
        return args
    }

    function runDiscover() {
        root.discoverState = "pending"
        root.call("discover")
    }

    // The compact CORE chip version: parse the version JSON the backend
    // surfaces (osmVersion holds the raw JSON string).
    function coreVersion() {
        try {
            const j = JSON.parse(root.osmVersion)
            return j.version || ""
        } catch (e) { return "" }
    }

    // The local catalog record for a region (or null) — "use cached file"
    // fills the PBF FILE field from its `path`.
    function catalogRecordFor(region) {
        if (!region) return null
        for (let i = 0; i < root.catalogRecords.length; i++)
            if (root.catalogRecords[i].region === region) return root.catalogRecords[i]
        return null
    }
    function cachedPathFor(region) {
        const rec = root.catalogRecordFor(region)
        return (rec && rec.path) ? rec.path : ""
    }

    function fmtBytes(n) {
        if (n >= 1e9) return (n / 1e9).toFixed(1) + " GB"
        if (n >= 1e6) return (n / 1e6).toFixed(0) + " MB"
        return (n / 1e3).toFixed(0) + " KB"
    }
    // Live-progress summary line for a running job: "downloading 45 / 80 MB"
    // (or "storing …"; total "—" when the transfer had no Content-Length).
    // percent-of-total only when the total is known.
    function jobProgressText(p) {
        const phase = p.phase_label || "working"
        const done = root.fmtBytes(p.done || 0)
        const total = (p.total || 0) > 0 ? root.fmtBytes(p.total) : "-"
        let t = phase + " " + done + " / " + total
        if ((p.total || 0) > 0)
            t += " · " + Math.min(100, Math.floor(100 * (p.done || 0) / p.total)) + "%"
        return t
    }
    function bytesOf(paths) {
        let t = 0
        for (const p of paths) if (root.regionSizes[p] !== undefined) t += root.regionSizes[p]
        return t
    }
    function toggleRegion(path) {
        root.selectedRegions = root.toggleIn(root.selectedRegions, path)
    }
    // Shared picker toggle: returns a fresh array, so reassigning the
    // selection property notifies every binding that reads it.
    function toggleIn(list, path) {
        const i = list.indexOf(path)
        if (i >= 0) list.splice(i, 1)
        else list.push(path)
        return list.slice()
    }

    // ---- Regions tab: statuses, sort, filter --------------------------------
    // Rows for the Regions model: the frozen list joined with the merged
    // on-chain statuses, filtered by the active toggle, registered first
    // (stable within each group by path).
    function regionRows() {
        let rows = []
        const q = root.regionSearch.trim().toLowerCase()
        for (let i = 0; i < root.regionList.length; i++) {
            const g = root.regionList[i]
            if (q.length > 0) {
                const hay = (g.path + " " + g.name).toLowerCase()
                if (!hay.includes(q)) continue
            }
            const s = root.regionStatuses[g.path]
            rows.push({
                path: g.path, name: g.name, level: g.level,
                registered: s ? (s.registered === true) : false,
                latest: (s && s.latest) ? String(s.latest) : "",
                mirrors: (s && s.mirrors !== undefined) ? Number(s.mirrors) : -1,
                registrars: (s && s.registrars !== undefined) ? Number(s.registrars) : -1,
                error: (s && s.error) ? String(s.error) : "",
                bytes: root.regionSizes[g.path] || 0
            })
        }
        if (root.regionFilter === "registered")
            rows = rows.filter(r => r.registered)
        else if (root.regionFilter === "not")
            rows = rows.filter(r => !r.registered)
        rows.sort((a, b) => {
            // registered-first is the default; name + size are pure sorts.
            if (root.regionSort === "name")
                return a.name < b.name ? -1 : (a.name > b.name ? 1 : 0)
            if (root.regionSort === "size")
                return a.bytes === b.bytes ? 0 : (a.bytes < b.bytes ? -1 : 1)
            if (a.registered !== b.registered) return a.registered ? -1 : 1
            return a.path < b.path ? -1 : (a.path > b.path ? 1 : 0)
        })
        return rows
    }

    function rebuildRegionModel() {
        regionModel.clear()
        const rows = root.regionRows()
        for (let i = 0; i < rows.length; i++) regionModel.append(rows[i])
    }

    function setRegionFilter(f) {
        if (root.regionFilter === f) return
        root.regionFilter = f
        root.rebuildRegionModel()
    }
    function setRegionSort(s) {
        if (root.regionSort === s) return
        root.regionSort = s
        root.rebuildRegionModel()
    }

    // Registered count across the whole set (the header line, not the
    // filtered view).
    function registeredShown() {
        let n = 0
        for (const k in root.regionStatuses)
            if (root.regionStatuses[k] && root.regionStatuses[k].registered === true) n++
        return n
    }

    // The Regions tab auto-checks the registry the first time it is opened
    // in a session with no statuses yet (the open result may have seeded
    // them from the state-file cache — then the user can Re-check).
    function maybeCheckStatuses() {
        if (root.currentTab !== 1) return
        if (Object.keys(root.regionStatuses).length > 0) return
        root.call("lookup_bulk", {})
    }

    // ---- Consumer tab: per-section single-select + the §01 fill chain -----
    function setFetchRegion(path) {
        root.fetchRegion = path
        // Clear the previous region's values; the lookup that follows fills
        // them (or explains why it can't).
        fCid.text = ""
        fMd5.text = ""
        root.fetchLookupRegion = ""
        if (path === "") {
            root.fetchFillState = "none"
            return
        }
        root.fetchFillState = "pending"
        root.fetchLookupRegion = path
        root.call("lookup", { region: path })
    }
    function setImportRegion(path) {
        root.importRegion = path
    }
    function setUpdateRegion(path) {
        root.updateRegion = path
    }
    // A user-driven save: pass the edited Connect form (guarded above), let
    // the core persist it, and flag that this open is a save so the result
    // handler seeds the fields back + shows the ✓ flash instead of folding
    // the section away.
    property bool connectSavePending: false
    function saveConnectFields() {
        root.connectSavePending = true
        root.call("open", root.openArgs(true))
    }
    Component.onCompleted: {
        // Boot: NO user config — load what's saved; the open result seeds
        // the Connect fields from the state file.
        root.call("open", root.openArgs(false))
        root.probeWallez()
    }

    function call(op, args, tag) {
        if (!root.bk) return
        root.pendingOp = tag || op
        const a = args || {}
        // Every fired op becomes a task the panel tracks to completion.
        // A recovery phrase is never kept in the task record.
        root.addTask(op, root.taskLabel(op, a),
                     op === "wallet_import" ? {} : a)
        root.bk.invokeOp(op, JSON.stringify(a))
    }

    function pretty(obj) { return JSON.stringify(obj, null, 2) }

    // ---- Task bookkeeping ---------------------------------------------------
    function addTask(op, label, args) {
        const t = {
            id: ++root.taskSeq,
            op: op,             // core op name ("host-run" for the loop's group task)
            label: label,
            args: args || {},   // kept for summaries the result doesn't echo
            startedAt: Date.now(),
            state: "running",   // running | done | error
            summary: ""
        }
        root.tasks = root.tasks.concat([t])
        return t.id
    }

    function taskIndex(id) {
        for (let i = 0; i < root.tasks.length; i++)
            if (root.tasks[i].id === id) return i
        return -1
    }

    // Patch one task: new object + array reassignment so the panel re-renders.
    function updateTask(id, patch) {
        const i = root.taskIndex(id)
        if (i < 0) return
        const arr = root.tasks.slice()
        arr[i] = Object.assign({}, root.tasks[i], patch)
        root.tasks = arr
        if (patch.state !== undefined && patch.state !== "running") root.pruneTasks()
    }

    // Keep the last ~8 completed tasks (running ones always stay).
    function pruneTasks() {
        const completedAt = []
        for (let i = 0; i < root.tasks.length; i++)
            if (root.tasks[i].state !== "running") completedAt.push(i)
        const excess = completedAt.length - 8
        if (excess <= 0) return
        const drop = completedAt.slice(0, excess)     // oldest completed first
        root.tasks = root.tasks.filter((t, i) => drop.indexOf(i) < 0)
    }

    function fmtElapsed(startedAt) {
        const s = Math.max(0, Math.floor((Date.now() - startedAt) / 1000))
        const m = Math.floor(s / 60)
        const r = s % 60
        return (m < 10 ? "0" : "") + m + ":" + (r < 10 ? "0" : "") + r
    }

    function taskLabel(op, args) {
        const region = args && args.region ? args.region : ""
        switch (op) {
            case "host":     return region ? "fetch " + region : "fetch"
            case "fetch":    return region ? "restore " + region : "restore"
            case "import":   return region ? "import " + region : "import"
            case "update":   return region ? "update " + region : "update"
            case "lookup":   return region ? "lookup " + region : "lookup"
            case "lookup_bulk": {
                const n = args && args.regions && args.regions !== "all"
                              ? String(args.regions).split(",").filter(s => s.trim().length > 0).length
                              : root.regionList.length > 0 ? root.regionList.length : root.regionsTotal
                return "registry check (" + n + " regions)"
            }
            case "register": return region ? "register " + region : "register"
            case "register_bulk": return "register batch"
            case "host_bulk":     return "fetch bulk"
            case "sizes": {
                const n = root.regionList.length > 0 ? root.regionList.length : root.regionsTotal
                return "sizes (" + n + " regions)"
            }
            case "wallet_create": return "generate app wallet"
            case "wallet_import": return "import app wallet"
            case "wallet_status": return "check app wallet"
            case "wallet_ensure_primary": return "finish wallet setup"
            case "sign_tx": return "anchor with app wallet"
            case "storage_status": return "check storage"
            case "probe_storage": return "probe storage"
            case "faucet_claim": return "claim faucet top-up"
            case "faucet_status": return "check faucet"
            case "open": return "open app"
            case "discover": return "check regions"
            case "regions": return "list regions"
            case "catalog": return "load catalog"
            default: return "working"
        }
    }

    // One-line summary of a finished task; the row elides on overflow.
    function taskSummary(op, r, t) {
        const res = r.result || {}
        switch (op) {
            case "host": {
                // On device · stored · (not) registered: joining the local
                // facts with the on-chain status makes the registration gap
                // visible right in the row ("on Logos" needs the wallet tx).
                const region = res.region || ""
                const st = root.regionStatuses[region]
                const onchain = st && st.registered === true
                              ? "registered ✓"
                              : (st && st.error ? "registry?" : "not registered")
                return region + " · " + String(res.cid || "").substring(0, 10)
                     + (res.bytes !== undefined ? "… · " + root.fmtBytes(res.bytes) : "")
                     + " · " + onchain
            }
            case "sizes":
                return (res.count !== undefined ? res.count : "?") + " regions · "
                     + (res.total_bytes !== undefined ? root.fmtBytes(res.total_bytes) : "?")
            case "fetch": {
                // Restore: downloaded from storage + verified against the
                // on-chain checksum + imported locally.
                const region = res.region || (t.args && t.args.region) || ""
                const bytes = res.bytes !== undefined ? root.fmtBytes(res.bytes) : ""
                const verified = res.md5_verified ? "md5 matches on-chain ✓" : ""
                return region + " · restored ✓"
                     + (bytes ? " · " + bytes : "")
                     + (verified ? " · " + verified : "")
            }
            case "import": {
                // Two result shapes: plain catalog import, or the full
                // verify+store+register-tx workflow.
                const region = res.region || (t.args && t.args.region) || ""
                const bytes = res.bytes !== undefined ? root.fmtBytes(res.bytes) : ""
                if (res.workflow === "verified+stored") {
                    const cid = String(res.cid || "").substring(0, 10)
                    const tx = res.tx ? " · anchoring in Wallez" : ""
                    return region + " · verified + stored ✓"
                         + (bytes ? " · " + bytes : "")
                         + (cid ? " · cid " + cid + "…" : "")
                         + tx
                }
                return region + " · imported ✓"
                     + (bytes ? " · " + bytes : "")
                     + (res.md5 ? " · md5 " + String(res.md5).substring(0, 8) + "…" : "")
            }
            case "update": {
                const region = (t.args && t.args.region) || ""
                const pub = res.published !== undefined && res.published !== null
                            ? "v" + res.published : ""
                if (res.status === "up_to_date")
                    return region + " · up to date - your file matches Geofabrik's latest"
                         + (pub ? " (" + pub + ")" : "")
                if (res.status === "update_available") {
                    const loc = res.local !== undefined && res.local !== null
                                ? "v" + res.local : "?"
                    return region + " · update available - " + loc + " → " + (pub || "?")
                }
                if (res.status === "not_imported")
                    return region + " · not in your catalog yet - latest published "
                         + (pub || "?")
                return region + " · checked"
            }
            case "probe_storage": {
                const ms = res.latency_ms !== undefined ? res.latency_ms + " ms" : ""
                if (res.message)
                    return String(res.message) + (ms ? " · " + ms : "")
                return res.ok ? "storage reachable ✓" : "storage unreachable ✗"
            }
            case "storage_status":
                return res.message ? String(res.message) : "storage checked"
            case "faucet_claim":
                return res.message ? String(res.message) : "faucet claim sent"
            case "faucet_status":
                return res.message ? String(res.message) : "faucet checked"
            case "register":
            case "register_bulk":
                return "registration transaction built"
            case "sign_tx": {
                if (res.included)
                    return (res.region || "") + " · signed + submitted ✓"
                         + (res.tx_hash ? " · " + String(res.tx_hash).substring(0, 10) + "…" : "")
                return (res.region || "") + " · sign failed"
                     + (res.error ? " · " + res.error : "")
            }
            case "wallet_create":
            case "wallet_import":
            case "wallet_ensure_primary": {
                const verb = op === "wallet_create" ? "wallet created"
                           : op === "wallet_import" ? "wallet imported"
                           : "wallet setup finished"
                const sync = res.sync === "failed" ? " · sync pending, anchoring will retry"
                           : res.sync === "pending" ? " · sync pending" : ""
                return res.account_id_hex
                    ? verb + " · account " + String(res.account_id_hex).substring(0, 10) + "…" + sync
                    : verb + sync
            }
            case "wallet_status":
                if (!res.present) return "no app wallet yet"
                if (res.needs_primary) return "app wallet found · setup not finished"
                return "app wallet · account " + String(res.account_id_hex || "").substring(0, 10) + "…"
            case "lookup_bulk": {
                const reg = res.registered_count !== undefined ? res.registered_count : "?"
                const total = res.count !== undefined ? res.count : "?"
                const unreachable = res.error_count !== undefined ? res.error_count : 0
                return reg + "/" + total + " registered"
                     + (unreachable > 0 ? " · " + unreachable + " unreachable" : "")
            }
            default:
                return "ok"
        }
    }

    // A result landed: resolve the OLDEST running task whose core op matches
    // the routed op (r.op when the core tags results, else the local
    // pendingOp tag, normalized back to the core name).
    function resolveTaskResult(op, r) {
        // A job dispatch ack is not the task's outcome — the task resolves
        // from job_status when the background work finishes.
        if (r.ok && r.result && r.result.job_id) return
        let core = op
        if (core === "regions-list") core = "regions"
        else if (core === "catalog-list") core = "catalog"
        else if (core.indexOf("lookup:") === 0) core = "lookup"
        let idx = -1
        for (let i = 0; i < root.tasks.length; i++) {
            const t = root.tasks[i]
            if (t.state === "running" && t.op === core) { idx = i; break }
        }
        if (idx < 0) return
        const t = root.tasks[idx]
        if (r.ok) {
            root.updateTask(t.id, { state: "done", summary: root.taskSummary(core, r, t) })
        } else {
            root.updateTask(t.id, { state: "error", summary: root.plainError(r.error) })
        }
    }

    // ---- The sequential host loop -------------------------------------------
    // host_bulk reports nothing until every region finishes, so the Host §02
    // buttons compute their region list exactly as their labels do and fire
    // the single-region `host` op one at a time — strictly sequential (each
    // next fires from the previous result; the RemoteObjects transport
    // drops ops fired while another is in flight) — and every result ticks
    // the grouped task. The core's host_bulk op is untouched (the CLI uses
    // it); the loop IS the progress mechanism.
    function startHostRun(regions) {
        if (root.hostLoopActive || regions.length === 0) return
        root.hostQueue = regions.slice()
        root.hostTotal = regions.length
        root.hostDoneCount = 0
        root.hostBytes = 0
        root.hostCurrent = ""
        root.hostRunRegions = []
        root.hostLoopActive = true
        root.hostTaskId = root.addTask("host-run",
            "fetch " + regions.length + (regions.length > 1 ? " regions" : " region"))
        root.hostNext()
    }

    function hostNext() {
        if (root.hostQueue.length === 0) return
        root.hostCurrent = root.hostQueue[0]
        root.hostQueue = root.hostQueue.slice(1)
        // Job mode: a real host runs minutes and its direct result never
        // survives the transport; the loop advances from job_status polls.
        const args = { region: root.hostCurrent, job: true }
        const reg = registrar.text.trim()
        if (/^[0-9a-fA-F]{64}$/.test(reg)) args.registrar_hex = reg
        root.call("host", args)
    }

    // ---- Job polling --------------------------------------------------------
    // One job_status per tick while polls are outstanding. The op is instant
    // server-side, but its result may be dropped by the transport: the
    // `lastResult` property sync silently no-ops on a byte-identical value
    // (see jobStatusInFlight above), and a frame colliding with another op in
    // flight can drop too. Either way the deadline re-arms the loop within a
    // few ticks instead of stalling forever.
    function pollJobs() {
        const ids = Object.keys(root.jobPolls)
        if (ids.length === 0 || !root.bk) return
        // Re-arm if a previous poll's result never landed (dropped/deduped).
        if (root.jobStatusInFlight && root.taskTick >= root.jobStatusPollDeadline) {
            root.jobStatusInFlight = false
            // No valid reply within the deadline. A dropped/deduped frame
            // happens occasionally and the next poll recovers; but a DEAD
            // module answers every poll with "" and never recovers. Count
            // consecutive misses so a sustained silence trips the failover
            // instead of polling a corpse forever.
            root.jobStatusMisses++
            if (root.jobStatusMisses >= root.jobStatusMissLimit) {
                root.failRunningJobs(
                    "module not responding - it may have crashed; restart Basecamp")
                return
            }
        }
        if (root.jobStatusInFlight) return
        root.jobStatusInFlight = true
        // Re-arm after ~3 ticks even if nothing arrives — the job_status op
        // is sub-millisecond server-side, so 3 s is a generous drop timeout.
        root.jobStatusPollDeadline = root.taskTick + 3
        root.bk.invokeOp("job_status", JSON.stringify({ job_id: ids[0] }))
    }

    // The module has stopped answering job_status (almost certainly crashed:
    // a segfault in the logos_host process kills it mid-job). Flip every
    // still-running job-tracked task to an error row so the user sees what
    // happened instead of a phantom "running" task, and stop the host loop +
    // polling. The rows stay (Clear removes them); the job threads are gone
    // with the process, so there is nothing server-side to keep tracking.
    function failRunningJobs(reason) {
        const dead = []
        for (let i = 0; i < root.tasks.length; i++) {
            if (root.tasks[i].state === "running") dead.push(root.tasks[i])
        }
        for (let i = 0; i < dead.length; i++) {
            root.updateTask(dead[i].id, { state: "error", summary: reason })
        }
        // If the host loop was mid-run, surface its group task too and halt.
        if (root.hostLoopActive) {
            root.hostLoopActive = false
            root.hostQueue = []
            root.updateTask(root.hostTaskId, { state: "error", summary: reason })
        }
        root.jobPolls = ({})
        root.jobStatusInFlight = false
        root.jobStatusPollDeadline = 0
        root.jobStatusMisses = 0
        root.clearWalletBusy()
    }

    function runningTaskFor(coreOp) {
        for (let i = 0; i < root.tasks.length; i++)
            if (root.tasks[i].state === "running" && root.tasks[i].op === coreOp)
                return root.tasks[i]
        return null
    }

    function taskById(id) {
        for (let i = 0; i < root.tasks.length; i++)
            if (root.tasks[i].id === id) return root.tasks[i]
        return null
    }

    // A wallet job result (early partial or final) into the popup. The
    // account and mnemonic are saved on disk before the testnet sync,
    // so the partial result already shows them; the final result only
    // settles the sync line. A closed popup is never repopulated with
    // a mnemonic it cleared on close.
    function applyWalletResult(op, res, isPartial, jobId) {
        if (!res) return
        if (op === "wallet_ensure_primary" && res.account_id_hex)
            root.fillRegistrarFromAppWallet(res.account_id_hex, !isPartial)
        if (!walletPopup.opened) return
        walletPopup.stage = "done"
        if (res.account_id_hex) {
            walletPopup.accountHex = res.account_id_hex
            walletPopup.accountB58 = res.account_id_b58 || ""
            walletPopup.needsPrimary = false
        }
        if (res.mnemonic && jobId !== root.walletMnemonicDismissedJobId
                && res.mnemonic !== walletPopup.mnemonic) {
            root.walletMnemonicJobId = jobId || ""
            walletPopup.mnemonic = res.mnemonic
            walletPopup.mnemonicSaved = false
            walletPopup.copiedMsg = ""
        }
        walletPopup.backupMsg = res.backup_dir
            ? "Your previous wallet was backed up to " + res.backup_dir + "."
            : walletPopup.backupMsg
        if (res.sync === "synced") {
            walletPopup.syncMsg = "Synced with the testnet"
                + (res.last_synced_block !== undefined && res.last_synced_block !== null
                   ? " to block " + res.last_synced_block : "") + "."
            walletPopup.balance = ""
        } else if (res.sync === "failed") {
            walletPopup.syncMsg = "Sync with the testnet did not finish. Your wallet and account are saved on this device; anchoring will sync again."
        } else if (res.account_id_hex) {
            walletPopup.syncMsg = "Saved on this device. Syncing with the testnet - you can save the recovery phrase now."
        } else {
            walletPopup.syncMsg = "Saved on this device. Finishing account setup..."
        }
        if (op === "wallet_create") {
            walletPopup.resultMsg = res.account_id_hex
                ? "Wallet created. Its account starts empty: claim a faucet top-up from the header before your first registration."
                : "Wallet saved on this device. Save the recovery phrase now while setup finishes."
        } else if (op === "wallet_import") {
            walletPopup.resultMsg = res.account_id_hex
                ? "Wallet imported. If its balance is low, claim a faucet top-up from the header before anchoring."
                : "Wallet saved on this device. Finishing account setup..."
        } else if (op === "wallet_ensure_primary") {
            walletPopup.resultMsg = "Wallet setup finished. This account is now your registrar."
        }
    }

    // A job_status result: resolve the attached task when the job finished;
    // host jobs also advance the sequential loop. While running, the reply
    // can carry live byte progress (host download/store, fetch) — surface it
    // on the row so the user sees "downloading 45 / 80 MB", not a bare timer.
    function onJobStatus(r) {
        root.jobStatusInFlight = false
        // A valid reply means the module is alive again (or the misses were
        // transient drops) — clear the dead-module streak.
        if (r.ok && r.result && r.result.id) root.jobStatusMisses = 0
        if (!r.ok || !r.result || !r.result.id) return
        const j = r.result
        const entry = root.jobPolls[j.id]
        if (!entry) return
        if (j.state === "running" || j.state === "cancelling") {
            // Wallet jobs publish the saved account (and mnemonic)
            // before the sync; show them now, not after minutes of
            // syncing that may still fail.
            if (j.partial_result
                    && (j.op === "wallet_create" || j.op === "wallet_import"
                        || j.op === "wallet_ensure_primary"))
                root.applyWalletResult(j.op, j.partial_result, true, j.id)
            // Live progress tick: update the row's summary (state stays
            // "running" so the elapsed timer keeps going).
            if (j.progress) {
                const task = root.tasks.find(x => x.id === entry.taskId)
                if (task) root.updateTask(task.id, {
                    summary: root.jobProgressText(j.progress)
                })
            }
            return   // still working; next tick re-polls
        }
        const next = Object.assign({}, root.jobPolls)
        delete next[j.id]
        root.jobPolls = next
        const task = root.tasks.find(x => x.id === entry.taskId)
        if (j.state === "done") {
            if (task) root.updateTask(task.id, {
                state: "done",
                summary: root.taskSummary(j.op, { ok: true, result: j.result }, task)
            })
            if (entry.host) root.onHostJobDone(j.result || {})
        } else if (j.state === "cancelled") {
            if (task) root.updateTask(task.id, { state: "error", summary: "cancelled" })
            if (entry.host) root.onHostJobError("cancelled")
        } else {
            if (task) root.updateTask(task.id, { state: "error", summary: root.plainError(j.error) })
            if (entry.host) root.onHostJobError(j.error || "fetch failed")
        }
        // A finished embedded-wallet anchoring job verifies by lookup,
        // exactly like a Wallez-submitted one.
        if (j.op === "sign_tx" && root.anchorCurrent && root.anchorCurrent.stage === "signing") {
            if (j.state === "done")
                root.verifyAnchor(root.anchorCurrent.regions, (j.result && j.result.tx_hash) || "")
            else
                root.finishAnchor(false, root.plainError(j.error))
        }
        // A finished wallet job resolves the setup popup: done stage
        // shows the account details; an error shows the failure with
        // its next step, in the popup. The mnemonic is never cleared
        // by a failure after it was shown.
        if (j.op === "wallet_create" || j.op === "wallet_import"
                || j.op === "wallet_ensure_primary" || j.op === "sign_tx") {
            root.clearWalletBusy()
            if (j.op !== "sign_tx") {
                if (j.state === "done" && j.result) {
                    root.applyWalletResult(j.op, j.result, false, j.id)
                } else if (walletPopup.opened) {
                    walletPopup.stage = "done"
                    walletPopup.syncMsg = ""
                    if (j.op === "wallet_ensure_primary")
                        walletPopup.needsPrimary = true
                    walletPopup.resultMsg = root.plainError(j.error)
                }
            }
        }
    }

    function onHostJobDone(res) {
        if (!root.hostLoopActive) return
        root.hostDoneCount++
        root.hostBytes += (res.bytes || 0)
        if (res.region) root.hostRunRegions = root.hostRunRegions.concat([res.region])
        root.updateTask(root.hostTaskId, {
            summary: "fetching " + root.hostDoneCount + "/" + root.hostTotal
                   + " · " + (res.region || root.hostCurrent) + " ✓ · "
                   + root.fmtBytes(root.hostBytes) + " so far"
        })
        if (root.hostDoneCount >= root.hostTotal) {
            root.hostLoopActive = false
            root.updateTask(root.hostTaskId, {
                state: "done",
                summary: root.hostDoneCount + " fetched · " + root.fmtBytes(root.hostBytes)
                       + " · verifying on-chain…"
            })
            // The run changed the catalog; refresh it for Consumer's "use
            // cached file", then re-check the on-chain registry for the
            // regions just fetched so their "registered" status is fresh.
            // job_status just returned, so the dispatcher is free.
            root.call("catalog", {}, "catalog-list")
        } else {
            root.hostNext()
        }
    }

    function onHostJobError(msg) {
        root.hostLoopActive = false
        root.updateTask(root.hostTaskId, {
            state: "error",
            summary: root.hostCurrent + ": " + msg
        })
    }

    // Clear the task panel: stop the host loop and all job polling, drop
    // completed rows. In-flight jobs keep running server-side (their bytes
    // land regardless); their results are simply not shown. Also unsticks
    // the incidental UI the dropped results would have reset.
    function clearTasks() {
        // Stop the CLIENT side: drop the host loop, job polling, and every
        // visible task row... Wallet jobs keep their poll: clearing the
        // panel must not lose a created wallet's mnemonic or strand
        // the busy state (the core likewise keeps running wallet jobs).
        const keptPolls = {}
        for (const id in root.jobPolls)
            if (root.jobPolls[id] && root.jobPolls[id].wallet)
                keptPolls[id] = root.jobPolls[id]
        root.jobPolls = keptPolls
        root.jobStatusInFlight = false
        root.jobStatusPollDeadline = 0
        root.jobStatusMisses = 0
        root.hostLoopActive = false
        root.hostQueue = []
        root.anchorQueue = []
        root.anchorCurrent = null
        root.anchorStatus = ""
        root.anchorVerifyRegions = []
        root.tasks = []
        if (root.sizesLoading) root.sizesLoading = false
        if (root.discoverState === "pending") root.discoverState = "ok"
        // ...and stop the SERVER side too: clear_jobs cancels every
        // running job for real (cooperative cancel flag polled by the
        // download/store streams, checked before import). The worker
        // unwinds to "cancelled", partial files are cleaned up, and
        // the long-job slot frees once it has actually stopped.
        // Direct invokeOp, not call(): bookkeeping, not a tracked task.
        if (root.bk) root.bk.invokeOp("clear_jobs", JSON.stringify({}))
    }

    // Runs from onOpResult for op "host" while a run is active; the
    // per-region task was already resolved by resolveTaskResult.
    function onHostResult(r) {
        if (!root.hostLoopActive) return
        if (r.ok && r.result) {
            root.hostDoneCount++
            root.hostBytes += (r.result.bytes || 0)
            root.updateTask(root.hostTaskId, {
                summary: "fetching " + root.hostDoneCount + "/" + root.hostTotal
                       + " · " + (r.result.region || root.hostCurrent) + " ✓ · "
                       + root.fmtBytes(root.hostBytes) + " so far"
            })
            if (root.hostDoneCount >= root.hostTotal) {
                root.hostLoopActive = false
                root.updateTask(root.hostTaskId, {
                    state: "done",
                    summary: root.hostDoneCount + " fetched · " + root.fmtBytes(root.hostBytes)
                })
                // The run just changed the catalog (the host op records each
                // hosted region): refresh it so "use cached file" in Consumer
                // §02 can offer what this run produced. Nothing else is in
                // flight (the last host result is this one), so the op is
                // safe to fire now.
                root.call("catalog", {}, "catalog-list")
            } else {
                root.hostNext()
            }
        } else {
            // A region failed: stop the run here. The per-region task row
            // carries the full error; the group carries region + message.
            root.hostLoopActive = false
            root.updateTask(root.hostTaskId, {
                state: "error",
                summary: root.hostCurrent + ": " + (r.error || "host failed")
            })
        }
    }

    // Route a completed op's result. Consoles per tab; the list-driving ops
    // (regions, lookup_bulk) also update the Regions tab's model, and the
    // fetch-region lookup drives the Consumer §01 auto-fill.
    //
    // Ops arrive tagged by the core with the CORE's op name (r.op in the
    // router), while locally-dispatched tags ("regions-list", "catalog-list")
    // still apply for cores that predate op tagging — every arm accepts
    // both. The startup chain is serialized (each op fired from the previous
    // result) because firing an op while another is still in flight can
    // silently drop it in the RemoteObjects transport. Order (v1.3.2):
    // open (seeds the picker from sizes/statuses cached in the state file) →
    // discover → regions → sizes (live refresh; fires catalog even on
    // error so the chain never strands) → catalog (the slow LEZ RPC,
    // last).
    function onOpResult(op, r) {
        root.resolveTaskResult(op, r)
        const consoleText = root.pretty(r)

        if (op === "open") {
            // The reachability dot tracks every open, ok or not.
            root.storageReach = r.ok ? "ok" : "fail"
            const wasSave = root.connectSavePending
            root.connectSavePending = false
            if (r.ok) {
                // Seed the Connect fields from what the state file now holds.
                // This is the persistence proof: whatever `open` loaded (and,
                // for a save, just wrote) is displayed — a saved edit comes
                // back, and at boot the saved values (not the placeholder
                // defaults) fill the fields.
                if (r.result) {
                    // Advanced endpoints seed exactly as saved; empty
                    // storage URL is auto-detect mode.
                    storageUrl.text = r.result.storage_url || ""
                    publicStorageUrl.text = r.result.public_storage_url || ""
                    faucetUrl.text = r.result.faucet_url || ""
                    if (r.result.geofabrik_url) geofabrikUrl.text = r.result.geofabrik_url
                    if (r.result.cache_dir) cacheDir.text = r.result.cache_dir
                    if (r.result.registrar_hex) registrar.text = r.result.registrar_hex
                    // A live Wallez connection outranks the saved value.
                    if (root.walletConnected && root.walletRegistrarHex.length)
                        registrar.text = root.walletRegistrarHex
                }
                // A user save: flash ✓ on every field and KEEP the section
                // open so the confirmation is visible. The auto-open folds
                // Connect away (a manual click can re-open it; a failed open
                // leaves it expanded).
                if (wasSave) {
                    storageUrl.showSaved()
                    publicStorageUrl.showSaved()
                    faucetUrl.showSaved()
                    geofabrikUrl.showSaved()
                    cacheDir.showSaved()
                    registrar.showSaved()
                } else if (secConnect) {
                    secConnect.expanded = false
                }
                // Seed the picker from the sizes cached in the state file so
                // it renders before the live `sizes` refresh lands.
                if (r.result && r.result.region_sizes) root.regionSizes = r.result.region_sizes
                // Same for the on-chain statuses: the Regions tab's badges
                // render from the cache until the first Re-check.
                if (r.result && r.result.region_statuses) {
                    root.regionStatuses = r.result.region_statuses
                    root.rebuildRegionModel()
                }
                // Detect storage (local, else public fallback) before
                // discover; the storage_status handler continues the
                // startup chain and sets the one status line.
                root.call("storage_status", {})
            }
        } else if (op === "storage_status") {
            if (r.ok && r.result) {
                root.storageMessage = r.result.message || ""
                root.storageReach = (r.result.source === "none") ? "fail" : "ok"
            }
            root.runDiscover()
        } else if (op === "faucet_claim") {
            root.setStatus(r.ok && r.result && r.result.message
                           ? String(r.result.message)
                           : root.plainError(r.error))
        } else if (op === "faucet_status") {
            if (r.ok && r.result && r.result.message)
                root.setStatus(String(r.result.message))
        } else if (op === "register" || op === "register_bulk") {
            // The envelope for the anchoring chunk being built.
            if (root.anchorCurrent && root.anchorCurrent.stage === "building") {
                if (r.ok && r.result)
                    root.proposeAnchor(r.result, root.anchorCurrent.regions)
                else
                    root.finishAnchor(false, root.plainError(r.error))
            }
        } else if (op === "import") {
            // Verify+store built a registration tx: anchor it through
            // Wallez right away when connected.
            if (r.ok && r.result && r.result.tx && root.walletConnected && !root.anchorCurrent) {
                root.anchorQueue = []
                root.proposeAnchor(r.result.tx, [r.result.region])
            }
        } else if (op === "sign_tx") {
            // Embedded-wallet fallback job: attach the poll so the
            // anchoring queue advances when signing finishes.
            if (r.ok && r.result && r.result.job_id) {
                root.setWalletBusy("Anchoring with the app wallet...")
                const t = root.runningTaskFor("sign_tx")
                const next = Object.assign({}, root.jobPolls)
                next[r.result.job_id] = { taskId: t ? t.id : -1, host: false, wallet: true }
                root.jobPolls = next
            } else {
                root.clearWalletBusy()
                if (root.anchorCurrent && root.anchorCurrent.stage === "signing")
                    root.finishAnchor(false, root.plainError(r.error))
            }
        } else if (op === "regions" || op === "regions-list") {
            if (r.ok && r.result && r.result.regions) {
                root.regionList = r.result.regions.map(g => ({
                    path: g.path, name: g.name, level: g.level }))
            }
            // Sizes here (not the catalog): the picker gets live numbers
            // before the slow LEZ catalog RPC runs at the end of the chain.
            root.sizesLoading = true
            root.call("sizes", {}, "sizes")
        } else if (op === "sizes") {
            if (r.ok && r.result && r.result.sizes) root.regionSizes = r.result.sizes
            root.sizesLoading = false
            // Catalog fires unconditionally (ok or not) so a failed sizes
            // op never strands the chain; if sizes is dropped in transport
            // the REGIONS chip refresh recovers the whole chain.
            root.call("catalog", {}, "catalog-list")
        } else if (op === "catalog" || op === "catalog-list") {
            // The core returns the catalog as a bare list under "result";
            // accept an object wrapper too in case that shape returns.
            const cat = Array.isArray(r.result)
                ? r.result
                : (r.result && r.result.catalog) || null
            if (r.ok && cat) {
                root.catalogRecords = cat
                root.hostedRegions = cat.map(c => c.region)
            } else {
                root.catalogRecords = []
                root.hostedRegions = []
            }
            // A fetch run just refreshed the catalog: now re-check the
            // on-chain registry for the fetched regions so their
            // "registered" badges (and the run summary) are fresh. One
            // batched call; the reply finalizes the group task row.
            if (root.hostRunRegions.length > 0 && root.hostTaskId >= 0) {
                root.hostRunCheck = root.hostRunRegions.slice()
                root.hostRunRegions = []
                root.call("lookup_bulk", { regions: root.hostRunCheck.join(",") })
            }
        } else if (op === "host") {
            if (r.ok && r.result && r.result.job_id) {
                // Job dispatch ack: attach the poll to the running task.
                const t = root.runningTaskFor("host")
                if (t) {
                    const next = Object.assign({}, root.jobPolls)
                    next[r.result.job_id] = { taskId: t.id, host: true }
                    root.jobPolls = next
                }
            } else {
                // Synchronous host result (old core, or a direct call).
                root.onHostResult(r)
            }
        } else if (op === "fetch") {
            if (r.ok && r.result && r.result.job_id) {
                const t = root.runningTaskFor("fetch")
                if (t) {
                    const next = Object.assign({}, root.jobPolls)
                    next[r.result.job_id] = { taskId: t.id, host: false }
                    root.jobPolls = next
                }
            }
        } else if (op === "job_status") {
            root.onJobStatus(r)
        } else if (op === "lookup_bulk") {
            if (r.ok && r.result && r.result.statuses) {
                // MERGE (mirrors the core's state-file merge): fetched
                // entries update, the rest survive.
                const merged = {}
                for (const k in root.regionStatuses) merged[k] = root.regionStatuses[k]
                for (const k in r.result.statuses) merged[k] = r.result.statuses[k]
                root.regionStatuses = merged
                root.rebuildRegionModel()
            }
            // Finalize the fetch-run group row with the on-chain verdict:
            // "N fetched · X · M/K registered" — M < K means anchoring
            // is still pending (the Regions tab badges
            // carry the per-region detail).
            if (root.hostRunCheck.length > 0 && root.hostTaskId >= 0) {
                let reg = 0
                for (let i = 0; i < root.hostRunCheck.length; i++) {
                    const s = root.regionStatuses[root.hostRunCheck[i]]
                    if (s && s.registered === true) reg++
                }
                const gt = root.taskById(root.hostTaskId)
                if (gt && gt.state === "done") {
                    root.updateTask(root.hostTaskId, {
                        summary: root.hostDoneCount + " fetched · "
                               + root.fmtBytes(root.hostBytes) + " · "
                               + reg + "/" + root.hostRunCheck.length
                               + (reg < root.hostRunCheck.length
                                  ? " registered - anchor to finish"
                                  : " registered ✓")
                    })
                }
                // The card under the fetch buttons: every region still
                // needing its wallet-signed registration transaction.
                root.lastRunPending = root.hostRunCheck.filter(p => {
                    const s = root.regionStatuses[p]
                    return !(s && s.registered === true)
                })
                root.hostRunCheck = []
            }
            // Anchoring verification: submitted counts only once the
            // registry reads the regions back as registered.
            if (root.anchorCurrent && root.anchorCurrent.stage === "verifying"
                    && root.anchorVerifyRegions.length > 0) {
                const regions = root.anchorVerifyRegions
                let reg = 0
                for (let i = 0; i < regions.length; i++) {
                    const st = root.regionStatuses[regions[i]]
                    if (st && st.registered === true) reg++
                }
                const label = regions.length === 1 ? regions[0] : regions.length + " regions"
                root.anchorVerifyRegions = []
                root.anchorCurrent = null
                root.lastRunPending = root.lastRunPending.filter(
                    p => regions.indexOf(p) < 0)
                if (root.anchorQueue.length > 0) {
                    root.setStatus("Anchored " + label + " ✓")
                    root.nextAnchorChunk()
                } else {
                    root.anchorStatus = ""
                    root.setStatus(reg === regions.length
                        ? "Anchored " + label + " on-chain ✓"
                        : "Submitted " + label + "; the registry has not confirmed it yet. Re-check in a minute.")
                }
            }
        } else if (op === "lookup") {
            root.onFetchLookupResult(r)
        } else if (op === "discover") {
            if (r.ok && r.result) {
                root.regionsAvailable = r.result.available !== undefined ? r.result.available : 0
                root.regionsTotal = r.result.total_set !== undefined ? r.result.total_set : 72
                root.discoverState = "ok"
                root.discoverError = ""
            } else {
                root.discoverState = "error"
                root.discoverError = r.error || "discover failed"
            }
            if (r.ok) root.call("regions", {}, "regions-list")
        } else if (op === "wallet_create" || op === "wallet_import"
                   || op === "wallet_ensure_primary") {
            // Job dispatch ack: attach the poll so the wallet work
            // resolves as its own task; the popup shows progress in
            // place and updates from the partial + final results.
            if (r.ok && r.result && r.result.job_id) {
                const busyText = op === "wallet_create"
                    ? "Generating wallet. Your recovery phrase appears here as soon as the wallet is saved; syncing with the testnet can take a couple of minutes..."
                    : op === "wallet_import"
                    ? "Importing wallet. The previous wallet is backed up first; syncing with the testnet can take a couple of minutes..."
                    : "Finishing wallet setup. Creating the primary account, then syncing with the testnet..."
                root.setWalletBusy(busyText)
                const t = root.runningTaskFor(op)
                const next = Object.assign({}, root.jobPolls)
                next[r.result.job_id] = { taskId: t ? t.id : -1, host: false, wallet: true }
                root.jobPolls = next
                if (walletPopup.opened) walletPopup.resultMsg = busyText
            } else {
                root.clearWalletBusy()
                if (walletPopup.opened) {
                    walletPopup.stage = "done"
                    walletPopup.syncMsg = ""
                    walletPopup.resultMsg = root.plainError(r.error)
                }
            }
        } else if (op === "wallet_status") {
            walletPopup.statusChecking = false
            if (!walletPopup.opened) {
                // Closed before the answer landed: populate nothing.
            } else if (r.ok && r.result && r.result.present
                       && r.result.needs_primary) {
                walletPopup.stage = "finish"
                walletPopup.needsPrimary = true
                walletPopup.accounts = r.result.accounts || []
                walletPopup.accountHex = ""
                walletPopup.accountB58 = ""
                walletPopup.mnemonic = ""
                walletPopup.balance = r.result.last_synced_block !== undefined
                             ? "synced to block " + r.result.last_synced_block : ""
                walletPopup.resultMsg = "Your app wallet exists, but setup is not finished yet."
            } else if (r.ok && r.result && r.result.present) {
                walletPopup.stage = "done"
                walletPopup.needsPrimary = false
                walletPopup.accounts = r.result.accounts || []
                walletPopup.accountHex = r.result.account_id_hex || ""
                walletPopup.accountB58 = r.result.account_id_b58 || ""
                if (!root.walletBusy) walletPopup.mnemonic = ""
                walletPopup.balance = r.result.last_synced_block !== undefined
                             ? "synced to block " + r.result.last_synced_block : ""
                walletPopup.syncMsg = root.walletBusy
                    ? "Syncing with the testnet - this account is already saved on this device." : ""
                walletPopup.resultMsg = "Wallet already set up. This is your app wallet account."
            } else if (r.ok && r.result) {
                // No wallet yet: intro, unless the user already moved
                // on to generate/import while the check was running.
                walletPopup.needsPrimary = false
                walletPopup.accounts = []
                if (walletPopup.stage === "done" || walletPopup.stage === "finish"
                        || walletPopup.stage === "intro") {
                    walletPopup.stage = "intro"
                    walletPopup.resultMsg = "No app wallet on this device yet. Generate a new one or import a recovery phrase."
                }
            } else {
                // The wallet files could not be opened: say so in the
                // popup, with the next step, never a silent intro.
                walletPopup.stage = "done"
                walletPopup.needsPrimary = false
                walletPopup.accountHex = ""
                walletPopup.accountB58 = ""
                walletPopup.balance = ""
                walletPopup.syncMsg = ""
                walletPopup.resultMsg = root.plainError(r.error)
            }
        }
        // The 1 Hz job_status polls are bookkeeping, not results — keep
        // them out of the output consoles. Likewise the deterministic
        // Consumer ops (fetch/import/update) when they SUCCEEDED: their
        // outcome is already shown as a human status line in the task row,
        // so dumping the raw JSON would just repeat it less readably.
        // Failed ops always dump, so the error is visible in full.
        const tailored = (op === "fetch" || op === "import" || op === "update" || op === "probe_storage" || op === "storage_status" || op === "faucet_claim" || op === "faucet_status" || op === "register" || op === "register_bulk" || op === "sign_tx" || op === "wallet_create" || op === "wallet_import" || op === "wallet_status" || op === "wallet_ensure_primary")
        const walletOp = (op === "wallet_create" || op === "wallet_import"
                          || op === "wallet_status" || op === "wallet_ensure_primary")
        if (op !== "job_status" && !walletOp && !(r.ok && tailored)) {
            if (root.currentTab === 0)      out.outputText  = consoleText
            else if (root.currentTab === 1) outR.outputText = consoleText
            else                            out2.outputText = consoleText
        }

        if (op === "regions" || op === "regions-list") {
            // The badges join the frozen list with whatever statuses are
            // already in hand (possibly none on a cold start).
            root.rebuildRegionModel()
        }
    }

    // The Consumer §01 auto-fill: the lookup fired by setFetchRegion lands
    // here (correlated by region — results arrive tagged only with the core
    // op name). Fill CID + MD5 on success; explain why not otherwise; the
    // fields stay editable either way.
    function onFetchLookupResult(r) {
        if (root.fetchLookupRegion === "") return
        const want = root.fetchLookupRegion
        const resultRegion = (r.result && r.result.region) || ""
        const errorText = r.error || ""
        // A result for a different region (a Regions-tab row click that was
        // in flight) is not ours: leave the chain pending.
        if (resultRegion !== want && errorText.indexOf(want) < 0) return
        root.fetchLookupRegion = ""
        if (r.ok && r.result) {
            const latest = r.result.latest
            if (latest && latest.cid) {
                fCid.text = latest.cid
                fMd5.text = latest.checksum || ""
                root.fetchFillState = "ok"
            } else {
                root.fetchFillState = "unregistered"
            }
        } else if (errorText.indexOf("is not registered") >= 0) {
            root.fetchFillState = "unregistered"
        } else {
            // Registry unreachable: leave the fields to be typed by hand.
            root.fetchFillState = "unreachable"
        }
    }


    Connections {
        target: root.bk
        function onLastResultChanged() {
            if (!root.bk || !root.bk.lastResult.length) return
            let r
            try { r = JSON.parse(root.bk.lastResult) }
            catch (e) { r = { ok: false, error: root.bk.lastResult } }
            // Results arrive as property syncs, not return values, so the op
            // that produced a result cannot be inferred from call order when
            // several are in flight. The core tags every result with "op";
            // fall back to the pending tag for cores that predate that.
            root.onOpResult(r.op || root.pendingOp, r)
        }
    }

    // ONE shared 1 Hz timer drives every running task row's elapsed readout
    // (cheap: it bumps a counter the elapsed bindings depend on).
    Timer {
        interval: 1000
        repeat: true
        running: root.runningTasks > 0
                 || (root.anchorCurrent !== null && root.anchorCurrent.stage === "polling")
        onTriggered: {
            root.taskTick++
            root.pollJobs()
            root.pollAnchor()
        }
    }

    // =====================================================================
    //  Inline components
    // =====================================================================


    component TabBtn: Item {
        id: btn
        readonly property var t: root   // design tokens + app state
        property int tabIndex: 0
        property string label: ""
        readonly property bool active: btn.t.currentTab === btn.tabIndex
        implicitWidth: tabLabel.implicitWidth + btn.t.sp6
        implicitHeight: btn.t.hit + 8
        activeFocusOnTab: true
        Keys.onPressed: function(event) {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                    || event.key === Qt.Key_Space) {
                btn.activate()
                event.accepted = true
            }
        }
        function activate() {
            btn.t.currentTab = btn.tabIndex
            // Opening the Regions tab kicks off the registry check when
            // the session has no statuses yet.
            if (btn.tabIndex === 1) btn.t.maybeCheckStatuses()
        }
        Rectangle {
            anchors.fill: parent
            anchors.topMargin: 4
            anchors.bottomMargin: 8
            radius: btn.t.rPill
            color: tabMouse.containsMouse && !btn.active ? btn.t.cPanelHi : "transparent"
            border.width: btn.activeFocus ? 2 : 0
            border.color: btn.t.cFocus
            Behavior on color { ColorAnimation { duration: btn.t.motionFast; easing.type: Easing.OutCubic } }
        }
        Text {
            id: tabLabel
            anchors.centerIn: parent
            anchors.verticalCenterOffset: -2
            text: btn.label
            font.family: btn.t.fSans
            font.pixelSize: btn.t.tBodyLg
            font.weight: btn.active ? Font.DemiBold : Font.Medium
            color: btn.active ? btn.t.cAccent
                 : (tabMouse.containsMouse ? btn.t.cInk : btn.t.cMuted)
            Behavior on color { ColorAnimation { duration: btn.t.motionFast; easing.type: Easing.OutCubic } }
        }
        MouseArea {
            id: tabMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: btn.activate()
        }
    }

    // A section heading that toggles: the whole bar is clickable, the
    // chevron rotates, and the Section below animates its body. The
    // click handler lives in Section (the head just emits the signal).
    component SectionHead: Item {
        id: head
        readonly property var t: root   // design tokens + app state
        property string numeral: ""
        property string heading: ""
        property bool expanded: true
        signal clicked()
        implicitWidth: headRow.implicitWidth
        implicitHeight: Math.max(head.t.hit, headRow.implicitHeight)
        Layout.fillWidth: true
        activeFocusOnTab: true
        Keys.onPressed: function(event) {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                    || event.key === Qt.Key_Space) {
                head.clicked()
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: head.t.rMd
            color: headMouse.containsMouse ? head.t.cPanel : "transparent"
            border.width: head.activeFocus ? 2 : 0
            border.color: head.t.cFocus
            Behavior on color { ColorAnimation { duration: head.t.motionFast; easing.type: Easing.OutCubic } }
        }
        RowLayout {
            id: headRow
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: head.t.sp2
            anchors.rightMargin: head.t.sp2
            spacing: head.t.sp3
            Text {
                text: "\u25b8"
                font.family: head.t.fMono
                font.pixelSize: head.t.tSmall
                color: head.t.cTealText
                rotation: head.expanded ? 90 : 0
                Behavior on rotation {
                    NumberAnimation { duration: head.t.motionMed; easing.type: Easing.OutCubic }
                }
                transformOrigin: Item.Center
            }
            Text {
                text: head.numeral
                font.family: head.t.fMono
                font.pixelSize: head.t.tCaption
                color: head.t.cTealText
            }
            Text {
                text: head.heading
                font.family: head.t.fSerif
                font.pixelSize: head.t.tTitle
                font.letterSpacing: -0.2
                color: head.t.cInk
                elide: Text.ElideRight
            }
            Rectangle {
                Layout.fillWidth: true
                Layout.leftMargin: head.t.sp1
                height: 1
                color: head.t.cHair
            }
        }
        MouseArea {
            id: headMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: head.clicked()
        }
    }

    // A collapsible section on a card surface: head (toggle) plus a
    // body whose height animates between 0 and its content height.
    // Expansion state is plain property state — manual toggles persist
    // for the session. The card keeps sections visually grouped
    // without layout jumps: only the body height animates.
    component Section: Rectangle {
        id: sec
        readonly property var t: root   // design tokens + app state
        property string numeral: ""
        property string heading: ""
        property bool expanded: true
        default property alias bodyData: body.data
        Layout.fillWidth: true
        implicitHeight: secCol.implicitHeight + sec.t.sp5 * 2
        radius: sec.t.rLg
        color: sec.t.cSurface
        border.width: 1
        border.color: sec.t.cHairSoft
        Behavior on implicitHeight {
            NumberAnimation { duration: sec.t.motionMed; easing.type: Easing.OutCubic }
        }
        ColumnLayout {
            id: secCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: sec.t.sp5
            spacing: sec.t.sp3
            SectionHead {
                numeral: sec.numeral
                heading: sec.heading
                expanded: sec.expanded
                onClicked: sec.expanded = !sec.expanded
            }
            Item {
                id: bodyClip
                Layout.fillWidth: true
                implicitHeight: sec.expanded ? body.implicitHeight : 0
                visible: implicitHeight > 0
                clip: true
                Behavior on implicitHeight {
                    NumberAnimation { duration: sec.t.motionMed; easing.type: Easing.OutCubic }
                }
                ColumnLayout {
                    id: body
                    anchors.left: parent.left
                    anchors.right: parent.right
                    height: implicitHeight
                    spacing: sec.t.sp3
                }
            }
        }
    }

    component Hint: Text {
        id: hintRoot
        readonly property var t: root   // design tokens + app state
        font.family: hintRoot.t.fSans
        font.pixelSize: hintRoot.t.tSmall
        lineHeight: 1.5
        lineHeightMode: Text.ProportionalHeight
        wrapMode: Text.Wrap
        color: hintRoot.t.cMuted
        Layout.fillWidth: true
    }

    // A labeled slot that hosts one input field. The field is supplied as
    // the default child. Optional extras: a caption line under the field
    // (dynamic — an empty string hides it), a reachability dot after the
    // label, and an ⓘ tooltip on the label.
    component FieldCell: ColumnLayout {
        id: cell
        readonly property var t: root   // design tokens + app state
        property string label: ""
        property string caption: ""          // "" hides the caption line
        property color captionColor: cell.t.cMuted
        property string dot: ""              // "ok" | "down" | "" - after the label
        property string info: ""             // ⓘ tooltip text on the label
        default property alias fieldData: slot.data
        Layout.fillWidth: true
        Layout.preferredWidth: 1     // equal-weight columns in grids/rows
        spacing: 6
        RowLayout {
            spacing: 6
            Text {
                text: cell.label
                font.family: cell.t.fSans
                font.pixelSize: 11
                font.letterSpacing: 1.0
                font.weight: Font.Medium
                color: cell.t.cMuted
            }
            Rectangle {
                visible: cell.dot.length > 0
                width: 6; height: 6; radius: 3
                Layout.alignment: Qt.AlignVCenter
                color: cell.dot === "ok" ? cell.t.cGood : cell.t.cBad
                MouseArea {
                    id: dotMouse
                    anchors.fill: parent
                    hoverEnabled: true
                }
                ToolTip.visible: dotMouse.containsMouse
                ToolTip.text: cell.dot === "ok" ? "Storage reachable" : "Storage unreachable"
                ToolTip.delay: 200
            }
            Text {
                visible: cell.info.length > 0
                text: "ⓘ"
                font.family: cell.t.fSans
                font.pixelSize: 11
                color: cell.t.cMuted
                Layout.alignment: Qt.AlignVCenter
                MouseArea {
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.WhatsThisCursor
                    ToolTip.visible: containsMouse
                    ToolTip.text: cell.info
                    ToolTip.delay: 200
                }
            }
            Item { Layout.fillWidth: true }
        }
        ColumnLayout { id: slot; Layout.fillWidth: true; spacing: 0 }
        Text {
            visible: cell.caption.length > 0
            Layout.fillWidth: true
            Layout.topMargin: -2
            text: cell.caption
            font.family: cell.t.fSans
            font.pixelSize: 11
            lineHeight: 1.4
            lineHeightMode: Text.ProportionalHeight
            wrapMode: Text.Wrap
            color: cell.captionColor
        }
    }

    // Every machine value (URL, hex id, path, region slug) is mono. Optional
    // validation states color the border: "invalid" amber, "valid" a quiet
    // green — otherwise the focus/hover hairline logic applies.
    component MonoField: TextField {
        id: control
        readonly property var t: root   // design tokens + app state
        property string validation: "none"   // none | valid | invalid
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignBottom
        implicitHeight: control.t.hit
        font.family: control.t.fMono
        font.pixelSize: control.t.tSmall
        color: control.t.cInk
        placeholderTextColor: control.t.cFaint
        selectionColor: Qt.rgba(1.0, 0.827, 0.157, 0.85)
        selectedTextColor: control.t.cOnAccent
        leftPadding: control.t.sp3
        rightPadding: control.t.sp3
        topPadding: control.t.sp2
        bottomPadding: control.t.sp2
        background: Rectangle {
            implicitHeight: control.t.hit
            radius: control.t.rMd
            color: control.readOnly ? control.t.cInputRo : control.t.cInput
            border.width: control.activeFocus ? 2 : 1
            border.color: control.validation === "invalid" ? control.t.cWarn
                        : control.validation === "valid" ? Qt.rgba(0.561, 0.710, 0.451, 0.65)
                        : control.activeFocus ? control.t.cFocus
                        : control.readOnly ? control.t.cHairSoft
                        : (control.hovered ? control.t.cBorder : control.t.cHair)
            Behavior on border.color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
    }

    // A persistent config value: a read-only display until the ✎ beside it
    // is clicked, then editable with a ✓ save / ✕ revert. Save re-fires
    // `open` (which persists the whole Connect form and re-seeds every field
    // from the state file), so the round-trip is visible proof the value
    // persisted. Used for every Connect field that survives a restart.
    component PersistField: RowLayout {
        id: pf
        readonly property var t: root   // design tokens + app state
        property alias text: fld.text
        property alias placeholderText: fld.placeholderText
        property alias validation: fld.validation
        property bool editing: false
        property string revert: ""           // value to restore on ✕
        property bool saved: false           // drives the "✓ saved" flash
        signal editEntered()
        signal editCancelled()
        Layout.fillWidth: true
        spacing: 6
        MonoField {
            id: fld
            Layout.fillWidth: true
            readOnly: !pf.editing
            onAccepted: if (pf.editing) pf.doSave()
            // While editing, a hover/focus cue is enough; the buttons carry
            // the affordance. Keep the field full-width minus the buttons.
        }
        // The affordance: ✎ to edit, then ✓ save + ✕ revert.
        GlyphButton {
            glyph: pf.editing ? "✓" : "✎"
            tip: pf.editing ? "Save (Enter)" : "Edit value"
            primary: pf.editing
            onClicked: {
                if (pf.editing) pf.doSave()
                else pf.doEdit()
            }
        }
        GlyphButton {
            glyph: "✕"
            tip: "Revert"
            visible: pf.editing
            onClicked: pf.doRevert()
        }
        Text {
            visible: pf.saved
            text: "✓ saved"
            font.family: pf.t.fSans
            font.pixelSize: 11
            font.weight: Font.Medium
            color: pf.t.cGood
            Layout.alignment: Qt.AlignVCenter
        }
        Timer {
            id: savedTimer
            interval: 2600
            onTriggered: pf.saved = false
        }
        function doEdit() {
            pf.revert = fld.text
            pf.editing = true
            fld.forceActiveFocus()
            fld.selectAll()
            pf.editEntered()
        }
        function doSave() {
            pf.editing = false
            // The central save re-fires open; the result handler calls
            // showSaved() on every field once the round-trip lands. If open
            // fails (e.g. a bad storage URL), the dot goes red and no flash.
            pf.t.saveConnectFields()
        }
        function doRevert() {
            fld.text = pf.revert
            pf.editing = false
            pf.editCancelled()
        }
        function showSaved() {
            pf.saved = true
            savedTimer.restart()
        }
    }

    // Primary action — the yellow accent, one per section. Disabled
    // is a quiet surface (never a dimmed yellow), focus is a visible
    // ring, press settles with a small scale that cannot shift layout.
    component PButton: Button {
        id: control
        readonly property var t: root   // design tokens + app state
        property string tip: ""
        leftPadding: control.t.sp5
        rightPadding: control.t.sp5
        topPadding: control.t.sp2
        bottomPadding: control.t.sp2
        implicitWidth: contentItem.implicitWidth + leftPadding + rightPadding
        implicitHeight: control.t.hit
        scale: control.pressed && control.enabled ? 0.98 : 1.0
        Behavior on scale { NumberAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        contentItem: Text {
            text: control.text
            font.family: control.t.fSans
            font.pixelSize: control.t.tBody
            font.weight: Font.DemiBold
            color: control.enabled ? control.t.cOnAccent : control.t.cDisabled
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
        background: Rectangle {
            radius: control.t.rMd
            color: !control.enabled ? control.t.cPanel
                 : control.pressed ? control.t.cAccentLo
                 : (control.hovered ? control.t.cAccentHi : control.t.cAccent)
            border.width: control.visualFocus ? 2 : 1
            border.color: control.visualFocus ? control.t.cInk
                        : control.enabled ? Qt.rgba(0, 0, 0, 0.18) : control.t.cHairSoft
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
        ToolTip.visible: control.tip.length > 0 && control.hovered
        ToolTip.text: control.tip
        ToolTip.delay: 300
    }

    // Small square glyph button (edit/save/revert beside persistent
    // fields). 40px hit target; `primary` is the filled accent state.
    component GlyphButton: Item {
        id: gb
        readonly property var t: root   // design tokens + app state
        property string glyph: ""
        property string tip: ""
        property bool primary: false
        signal clicked()
        width: gb.t.hit
        height: gb.t.hit
        Layout.alignment: Qt.AlignVCenter
        activeFocusOnTab: true
        Keys.onPressed: function(event) {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                    || event.key === Qt.Key_Space) {
                gb.clicked()
                event.accepted = true
            }
        }
        Rectangle {
            anchors.centerIn: parent
            width: 32
            height: 32
            radius: gb.t.rSm
            color: gb.primary ? (ma.pressed ? gb.t.cAccentLo : (ma.containsMouse ? gb.t.cAccentHi : gb.t.cAccent))
                              : (ma.pressed ? gb.t.cPanelHi
                                            : (ma.containsMouse ? gb.t.cPanelHi : gb.t.cPanel))
            border.width: gb.activeFocus ? 2 : 1
            border.color: gb.activeFocus ? gb.t.cFocus
                        : gb.primary ? Qt.rgba(0, 0, 0, 0.18)
                        : (ma.containsMouse ? gb.t.cBorder : gb.t.cHair)
            Behavior on color { ColorAnimation { duration: gb.t.motionFast; easing.type: Easing.OutCubic } }
            Text {
                anchors.fill: parent
                text: gb.glyph
                font.family: gb.t.fSans
                font.pixelSize: gb.t.tBody
                color: gb.primary ? gb.t.cOnAccent : gb.t.cMuted
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
            }
        }
        MouseArea {
            id: ma
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: gb.clicked()
            ToolTip.visible: gb.tip.length > 0 && ma.containsMouse
            ToolTip.delay: 300
            ToolTip.text: gb.tip
        }
    }

    // Secondary action — steel teal outline on the canvas.
    component SButton: Button {
        id: control
        readonly property var t: root   // design tokens + app state
        property string tip: ""
        leftPadding: control.t.sp4
        rightPadding: control.t.sp4
        topPadding: control.t.sp2
        bottomPadding: control.t.sp2
        implicitWidth: contentItem.implicitWidth + leftPadding + rightPadding
        implicitHeight: control.t.hit
        scale: control.pressed && control.enabled ? 0.98 : 1.0
        Behavior on scale { NumberAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        contentItem: Text {
            text: control.text
            font.family: control.t.fSans
            font.pixelSize: control.t.tBody
            font.weight: Font.Medium
            color: !control.enabled ? control.t.cDisabled
                 : (control.hovered ? control.t.cInk : control.t.cTan)
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
        background: Rectangle {
            radius: control.t.rMd
            color: !control.enabled ? "transparent"
                 : control.pressed ? Qt.rgba(0.373, 0.475, 0.486, 0.30)
                 : (control.hovered ? Qt.rgba(0.373, 0.475, 0.486, 0.18) : "transparent")
            border.width: control.visualFocus ? 2 : 1
            border.color: control.visualFocus ? control.t.cFocus
                        : control.enabled ? Qt.rgba(0.373, 0.475, 0.486, 0.85) : control.t.cHairSoft
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
        ToolTip.visible: control.tip.length > 0 && control.hovered
        ToolTip.text: control.tip
        ToolTip.delay: 300
    }

    // Ghost action — text only until hover; for dismiss/cancel/clear.
    component GButton: Button {
        id: control
        readonly property var t: root   // design tokens + app state
        property string tip: ""
        leftPadding: control.t.sp3
        rightPadding: control.t.sp3
        topPadding: control.t.sp2
        bottomPadding: control.t.sp2
        implicitWidth: contentItem.implicitWidth + leftPadding + rightPadding
        implicitHeight: control.t.hit
        contentItem: Text {
            text: control.text
            font.family: control.t.fSans
            font.pixelSize: control.t.tBody
            font.weight: Font.Medium
            color: !control.enabled ? control.t.cDisabled
                 : (control.hovered ? control.t.cInk : control.t.cMuted)
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
        background: Rectangle {
            radius: control.t.rMd
            color: control.pressed ? control.t.cPanelHi
                 : (control.hovered ? control.t.cPanel : "transparent")
            border.width: control.visualFocus ? 2 : 0
            border.color: control.t.cFocus
            Behavior on color { ColorAnimation { duration: control.t.motionFast; easing.type: Easing.OutCubic } }
        }
        ToolTip.visible: control.tip.length > 0 && control.hovered
        ToolTip.text: control.tip
        ToolTip.delay: 300
    }

    // A selected-region chip: mono label + a real remove target.
    component RegionChip: Rectangle {
        id: chip
        readonly property var t: root   // design tokens + app state
        property string label: ""
        signal removed()
        radius: chip.t.rPill
        color: chipMouse.containsMouse ? chip.t.cPanelHi : chip.t.cPanel
        border.width: 1
        border.color: chipMouse.containsMouse ? chip.t.cBorder : chip.t.cHair
        width: chipRow.implicitWidth + chip.t.sp5
        height: 36
        Behavior on color { ColorAnimation { duration: chip.t.motionFast; easing.type: Easing.OutCubic } }
        RowLayout {
            id: chipRow
            anchors.centerIn: parent
            spacing: chip.t.sp2
            Text {
                text: chip.label
                font.family: chip.t.fMono
                font.pixelSize: chip.t.tCaption
                color: chip.t.cTan
                elide: Text.ElideRight
            }
            Text {
                text: "\u00d7"
                font.family: chip.t.fSans
                font.pixelSize: chip.t.tBodyLg
                color: chipMouse.containsMouse ? chip.t.cInk : chip.t.cMuted
            }
        }
        MouseArea {
            id: chipMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: chip.removed()
        }
    }

    // One option in a segmented filter/sort control.
    component SegBtn: Rectangle {
        id: seg
        readonly property var t: root   // design tokens + app state
        property string label: ""
        property bool active: false
        signal clicked()
        radius: seg.t.rPill
        height: 36
        width: segLabel.implicitWidth + seg.t.sp5
        color: seg.active ? Qt.rgba(1.0, 0.827, 0.157, 0.14)
             : (segMouse.containsMouse ? seg.t.cPanelHi : "transparent")
        border.width: 1
        border.color: seg.active ? Qt.rgba(1.0, 0.827, 0.157, 0.55)
                    : (segMouse.containsMouse ? seg.t.cBorder : seg.t.cHairSoft)
        Behavior on color { ColorAnimation { duration: seg.t.motionFast; easing.type: Easing.OutCubic } }
        Text {
            id: segLabel
            anchors.centerIn: parent
            text: seg.label
            font.family: seg.t.fSans
            font.pixelSize: seg.t.tSmall
            font.weight: seg.active ? Font.DemiBold : Font.Medium
            color: seg.active ? seg.t.cAccent : seg.t.cMuted
        }
        MouseArea {
            id: segMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: seg.clicked()
        }
    }

    // A status banner: tone stripe + title + wrapped body. Used for
    // module errors and finish-on-chain; never blocks the page.
    component Banner: Rectangle {
        id: banner
        readonly property var t: root   // design tokens + app state
        property string tone: "info"   // info | warn | error
        property string title: ""
        property string body: ""
        Layout.fillWidth: true
        implicitHeight: bannerCol.implicitHeight + banner.t.sp5
        radius: banner.t.rLg
        color: banner.tone === "error" ? Qt.rgba(0.631, 0.525, 0.388, 0.10)
             : banner.tone === "warn" ? Qt.rgba(0.788, 0.635, 0.247, 0.10)
             : Qt.rgba(0.776, 0.922, 0.969, 0.08)
        border.width: 1
        border.color: banner.tone === "error" ? Qt.rgba(0.631, 0.525, 0.388, 0.40)
                    : banner.tone === "warn" ? Qt.rgba(0.788, 0.635, 0.247, 0.40)
                    : Qt.rgba(0.776, 0.922, 0.969, 0.28)
        opacity: banner.visible ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: banner.t.motionMed; easing.type: Easing.OutCubic } }
        Rectangle {
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            anchors.margins: banner.t.sp3
            width: 3
            radius: 2
            color: banner.tone === "error" ? banner.t.cBrown
                 : banner.tone === "warn" ? banner.t.cWarn : banner.t.cInfo
        }
        ColumnLayout {
            id: bannerCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.leftMargin: banner.t.sp6
            anchors.rightMargin: banner.t.sp4
            anchors.topMargin: banner.t.sp3
            spacing: banner.t.sp1
            Text {
                visible: banner.title.length > 0
                text: banner.title
                font.family: banner.t.fSans
                font.pixelSize: banner.t.tCaption
                font.letterSpacing: 1.4
                font.weight: Font.Medium
                color: banner.tone === "error" ? banner.t.cBrown
                     : banner.tone === "warn" ? banner.t.cWarn : banner.t.cInfo
            }
            Text {
                Layout.fillWidth: true
                text: banner.body
                wrapMode: Text.Wrap
                font.family: banner.t.fMono
                font.pixelSize: banner.t.tCaption
                lineHeight: 1.45
                lineHeightMode: Text.ProportionalHeight
                color: banner.t.cTan
            }
        }
    }

    // Progress track for fetch/host runs: determinate when the caller
    // knows done/total, otherwise a sliding indeterminate segment.
    // Height is fixed so showing it never shifts the layout below.
    component ProgressTrack: Item {
        id: track
        readonly property var t: root   // design tokens + app state
        property real fraction: -1   // 0..1, or -1 for indeterminate
        property string label: ""
        Layout.fillWidth: true
        implicitHeight: label.length > 0 ? 34 : 8
        ColumnLayout {
            anchors.fill: parent
            spacing: track.t.sp1
            Text {
                visible: track.label.length > 0
                text: track.label
                font.family: track.t.fMono
                font.pixelSize: track.t.tCaption
                color: track.t.cMuted
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            Rectangle {
                Layout.fillWidth: true
                height: 6
                radius: 3
                color: track.t.cInput
                clip: true
                Rectangle {
                    visible: track.fraction >= 0
                    height: parent.height
                    radius: 3
                    color: track.t.cAccent
                    width: parent.width * Math.max(0, Math.min(1, track.fraction))
                    Behavior on width { NumberAnimation { duration: track.t.motionMed; easing.type: Easing.OutCubic } }
                }
                Rectangle {
                    visible: track.fraction < 0
                    height: parent.height
                    radius: 3
                    color: track.t.cAccent
                    width: parent.width * 0.28
                    SequentialAnimation on x {
                        running: track.visible && track.fraction < 0
                        loops: Animation.Infinite
                        NumberAnimation {
                            from: -track.width * 0.28
                            to: track.width
                            duration: 1200
                            easing.type: Easing.InOutQuad
                        }
                    }
                }
            }
        }
    }

    // The region-picker popup every picker shares (Host §02 is multi-select;
    // the three Consumer pickers are single-select). The frozen set
    // with live sizes. Selection state lives with the caller — the popup
    // only reports clicks through `picked`; single-select mode closes on
    // the pick.
    component RegionPickPopup: Popup {
        id: rpp
        readonly property var t: root   // design tokens + app state
        // Paths currently selected (multi mode; the glyph shows ×).
        property var selection: []
        // The selected path (single mode; the glyph shows ×, click closes).
        property string single: ""
        property bool singleSelect: false
        signal picked(string path)
        x: 0
        width: Math.min(520, Math.max(320, rpp.t.width - 64))
        height: 400
        padding: 1
        enter: Transition {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: rpp.t.motionMed; easing.type: Easing.OutCubic }
            NumberAnimation { property: "scale"; from: 0.98; to: 1; duration: rpp.t.motionMed; easing.type: Easing.OutCubic }
        }
        exit: Transition {
            NumberAnimation { property: "opacity"; from: 1; to: 0; duration: rpp.t.motionFast; easing.type: Easing.OutCubic }
        }

        // Placement: above the button when it fits, else below with a height
        // clamped to the window — on a 1280x800 screen the Host §02 button
        // sits ~315 px down, so a fixed 400 px popup hanging upwards had its
        // filter field (and the first rows) clipped above the screen top.
        // `anchorItem` is the button that opens the popup.
        property Item anchorItem: null
        function place() {
            // The popup's parent is the anchor button, so y is relative to it:
            // above = -(height + gap), below = +height + gap. Only the
            // button's absolute position decides whether "above" fits.
            const gap = 8
            const btn = rpp.anchorItem
            const winH = rpp.t.height > 0 ? rpp.t.height : 800
            const bottomAbs = btn ? btn.mapToItem(null, 0, btn.height).y
                                  : rpp.parent.height
            const above = bottomAbs - gap
            const below = winH - bottomAbs - gap
            const want = 400
            if (above >= want) {
                rpp.height = want
                rpp.y = -(want + gap)
            } else if (below >= Math.min(want, above)) {
                rpp.height = Math.max(180, Math.min(want, below))
                rpp.y = gap
            } else {
                rpp.height = Math.max(180, Math.min(want, above))
                rpp.y = -(rpp.height + gap)
            }
        }
        onOpened: rpp.place()
        background: Rectangle {
            radius: rpp.t.rLg
            color: rpp.t.cSurface
            border.width: 1
            border.color: rpp.t.cBorder
        }
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: rpp.t.sp3
            spacing: rpp.t.sp2
            RowLayout {
                Layout.fillWidth: true
                spacing: rpp.t.sp2
                MonoField {
                    id: pickSearch
                    Layout.fillWidth: true
                    implicitHeight: 36
                    placeholderText: "Filter regions..."
                    font.pixelSize: rpp.t.tCaption
                    onTextChanged: pickModel.update()
                }
                Text {
                    text: rpp.t.sizesLoading ? "sizes…" : rpp.t.regionList.length + " regions"
                    font.family: rpp.t.fSans
                    font.pixelSize: 10
                    color: rpp.t.cMuted
                }
            }
            ListView {
                id: pickList
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                ScrollBar.vertical: ConsoleScrollBar { }
                model: ListModel {
                    id: pickModel
                    function update() {
                        clear()
                        const needle = (pickSearch.text || "").toLowerCase()
                        for (const g of rpp.t.regionList) {
                            if (needle.length === 0
                                || g.path.toLowerCase().indexOf(needle) >= 0
                                || (g.name||"").toLowerCase().indexOf(needle) >= 0) {
                                append({ path: g.path, name: g.name, level: g.level })
                            }
                        }
                    }
                }
                delegate: Rectangle {
                    width: pickList.width
                    height: 44
                    radius: rpp.t.rMd
                    color: rpp.isSelected(model.path) ? Qt.rgba(1.0, 0.827, 0.157, 0.10)
                         : (pickMouse.containsMouse ? rpp.t.cSurfaceHi : "transparent")
                    Behavior on color { ColorAnimation { duration: rpp.t.motionFast; easing.type: Easing.OutCubic } }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        spacing: 8
                        Text {
                            text: rpp.isSelected(model.path) ? "\u2713" : "\u00b7"
                            color: rpp.isSelected(model.path) ? rpp.t.cAccent : rpp.t.cFaint
                            font.pixelSize: rpp.t.tBody
                            Layout.preferredWidth: 16
                            horizontalAlignment: Text.AlignHCenter
                        }
                        Text {
                            text: model.path
                            font.family: rpp.t.fMono
                            font.pixelSize: 11
                            color: rpp.t.cInk
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                        }
                        Text {
                            text: rpp.t.regionSizes[model.path] !== undefined
                                  ? rpp.t.fmtBytes(rpp.t.regionSizes[model.path]) : ""
                            font.family: rpp.t.fMono
                            font.pixelSize: 10
                            color: rpp.t.cMuted
                        }
                    }
                    MouseArea {
                        id: pickMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            rpp.picked(model.path)
                            // Single-select: choosing IS the whole answer —
                            // close the popup.
                            if (rpp.singleSelect) rpp.close()
                        }
                    }
                }
                Connections {
                    target: root
                    function onRegionListChanged() { pickModel.update() }
                    function onRegionSizesChanged() { pickModel.update() }
                }
                Component.onCompleted: pickModel.update()
            }
        }
        function isSelected(path) {
            if (rpp.singleSelect) return path === rpp.single
            return rpp.selection.indexOf(path) >= 0
        }
    }

    // The wallet setup popup: generate a fresh app wallet, import one
    // from a recovery phrase, or finish setup on a wallet that exists
    // without a primary account. The app wallet holds its keys in a
    // wallet file on this device (~/.logos-osm/wallet/) and signs
    // registrations itself; Wallez is the separate approval-based
    // wallet. Every state lands somewhere useful: status errors render
    // here with their next step, and Show my wallet never dead-ends.
    component WalletPopup: Popup {
        id: wp
        readonly property var t: root   // design tokens + app state
        // "intro" | "generate" | "import" | "finish" | "done"
        property string stage: "intro"
        property string resultMsg: ""
        property string syncMsg: ""
        property string backupMsg: ""
        property string copiedMsg: ""
        property string accountHex: ""
        property string accountB58: ""
        property string balance: ""
        property string mnemonic: ""
        property bool mnemonicSaved: false
        property bool importConfirm: false
        property bool needsPrimary: false
        property var accounts: []
        property bool statusChecking: false
        anchors.centerIn: parent
        width: Math.min(560, Math.max(320, wp.t.width - 64))
        height: Math.min(660, Math.max(420, wp.t.height - 64))
        padding: wp.t.sp5
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        enter: Transition {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: wp.t.motionMed; easing.type: Easing.OutCubic }
            NumberAnimation { property: "scale"; from: 0.98; to: 1; duration: wp.t.motionMed; easing.type: Easing.OutCubic }
        }
        exit: Transition {
            NumberAnimation { property: "opacity"; from: 1; to: 0; duration: wp.t.motionFast; easing.type: Easing.OutCubic }
        }
        background: Rectangle {
            color: wp.t.cSurface
            border.color: wp.t.cBorder
            border.width: 1
            radius: wp.t.rLg
        }
        function clearSecrets() {
            wp.mnemonic = ""
            wp.mnemonicSaved = false
            wp.copiedMsg = ""
            wp.importConfirm = false
            importMnemonic.text = ""
        }
        function showMyWallet() {
            wp.statusChecking = true
            wp.resultMsg = "Checking your app wallet..."
            wp.t.call("wallet_status", {})
        }
        function startGenerate() {
            if (wp.t.walletBusy) return
            wp.t.setWalletBusy("Generating wallet. Your recovery phrase appears here as soon as the wallet is saved; syncing with the testnet can take a couple of minutes...")
            wp.resultMsg = wp.t.walletBusyText
            wp.t.call("wallet_create", {})
        }
        function startImport() {
            if (wp.t.walletBusy || !wp.importConfirm) return
            const phrase = importMnemonic.text.trim()
            if (!phrase.length) return
            wp.t.setWalletBusy("Importing wallet. The previous wallet is backed up first; syncing with the testnet can take a couple of minutes...")
            wp.resultMsg = wp.t.walletBusyText
            wp.t.call("wallet_import", { "mnemonic": phrase })
            importMnemonic.text = ""
            wp.importConfirm = false
        }
        function startFinish() {
            if (wp.t.walletBusy) return
            wp.t.setWalletBusy("Finishing wallet setup. Creating the primary account, then syncing with the testnet...")
            wp.resultMsg = wp.t.walletBusyText
            wp.t.call("wallet_ensure_primary", {})
        }
        onOpened: {
            wp.stage = "intro"; wp.resultMsg = ""; wp.syncMsg = ""
            wp.backupMsg = ""; wp.accountHex = ""; wp.accountB58 = ""
            wp.balance = ""; wp.needsPrimary = false; wp.accounts = []
            wp.clearSecrets()
            // An existing wallet shows its account (or the finish-setup
            // state) immediately; no wallet -> the intro. Opening the
            // sealed wallet takes a moment, so show the check running.
            wp.showMyWallet()
        }
        onClosed: {
            // The mnemonic and any typed phrase live only while the
            // popup is open, and a still-running create job must not
            // put the mnemonic back when the popup reopens.
            if (wp.mnemonic.length)
                wp.t.walletMnemonicDismissedJobId = wp.t.walletMnemonicJobId
            wp.clearSecrets()
            wp.stage = "intro"
            wp.resultMsg = ""; wp.syncMsg = ""; wp.backupMsg = ""
            wp.accountHex = ""; wp.accountB58 = ""; wp.balance = ""
            wp.needsPrimary = false; wp.accounts = []
            wp.statusChecking = false
        }
        ColumnLayout {
            anchors.fill: parent
            spacing: 12
            Text {
                Layout.fillWidth: true
                text: wp.stage === "finish" ? "Finish wallet setup" : "Set up a LEZ wallet"
                font.family: wp.t.fSerif
                font.pixelSize: 18
                color: wp.t.cInk
            }
            // The convenience-wallet warning is always visible, in
            // every stage, until a real user password exists.
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: warnText.implicitHeight + 16
                radius: wp.t.rMd
                color: Qt.rgba(0.788, 0.635, 0.247, 0.10)
                border.width: 1
                border.color: Qt.rgba(0.788, 0.635, 0.247, 0.45)
                Text {
                    id: warnText
                    anchors.fill: parent
                    anchors.margins: 8
                    text: "Testnet convenience wallet: it has no password you choose yet, so anyone who can read this device's files could use it. Do not put anything of real value in it. A real password is planned."
                    font.family: wp.t.fSans
                    font.pixelSize: 11
                    color: wp.t.cWarn
                    wrapMode: Text.Wrap
                    lineHeight: 1.35
                    lineHeightMode: Text.ProportionalHeight
                }
            }
            // Progress: a click always gets feedback, in place.
            RowLayout {
                Layout.fillWidth: true
                visible: wp.t.walletBusy || wp.statusChecking
                spacing: 10
                BusyIndicator {
                    running: wp.t.walletBusy || wp.statusChecking
                    implicitWidth: 20
                    implicitHeight: 20
                }
                Text {
                    Layout.fillWidth: true
                    text: wp.t.walletBusy ? wp.t.walletBusyText
                                           : "Checking your app wallet..."
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
            }
            Text {
                Layout.fillWidth: true
                visible: wp.stage === "intro"
                text: "A LEZ wallet holds the account that signs your region registrations on-chain. Without one, the app can build registration transactions but can't submit them. Generate a fresh app wallet here, or import one from a recovery phrase. The app wallet is stored at ~/.logos-osm/wallet/ and signs itself, with no approval step. Connect Wallez instead if you want approvals in your wallet app."
                font.family: wp.t.fSans
                font.pixelSize: 12
                color: wp.t.cMuted
                wrapMode: Text.Wrap
                lineHeight: 1.4
                lineHeightMode: Text.ProportionalHeight
            }
            Text {
                Layout.fillWidth: true
                visible: wp.stage === "intro" && wp.resultMsg.length > 0
                         && !wp.statusChecking && !wp.t.walletBusy
                text: wp.resultMsg
                font.family: wp.t.fSans
                font.pixelSize: 12
                color: wp.t.cTan
                wrapMode: Text.Wrap
            }
            // ---- intro buttons ----
            RowLayout {
                Layout.fillWidth: true
                visible: wp.stage === "intro"
                spacing: 10
                PButton {
                    text: "Generate new"
                    tip: "Creates a fresh app wallet: a new keypair, a primary account on the LEZ testnet (it starts empty; claim a faucet top-up after), and a recovery mnemonic you must save."
                    enabled: !wp.t.walletBusy && !wp.statusChecking
                    onClicked: { wp.resultMsg = ""; wp.stage = "generate" }
                }
                PButton {
                    text: "Import from phrase"
                    tip: "Restores an app wallet from an existing 12/24-word recovery mnemonic. The current wallet is moved to a timestamped backup first, never deleted."
                    enabled: !wp.t.walletBusy && !wp.statusChecking
                    onClicked: { wp.resultMsg = ""; wp.stage = "import" }
                }
                Item { Layout.fillWidth: true }
                GButton {
                    text: "Cancel"
                    onClicked: wp.close()
                }
            }
            // ---- generate ----
            ColumnLayout {
                Layout.fillWidth: true
                visible: wp.stage === "generate"
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    text: "A new app wallet and its primary account will be created. The account starts empty: claim a faucet top-up from the header before your first registration. You'll get a recovery mnemonic here as soon as the wallet is saved - write it down; it's the only way to recover the keys if the wallet file is lost."
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
                RowLayout {
                    spacing: 10
                    PButton {
                        text: wp.t.walletBusy ? "Generating..." : "Generate"
                        enabled: !wp.t.walletBusy
                        onClicked: wp.startGenerate()
                    }
                    GButton {
                        text: "Back"
                        enabled: !wp.t.walletBusy
                        onClicked: { wp.resultMsg = ""; wp.stage = "intro" }
                    }
                }
            }
            // ---- import ----
            ColumnLayout {
                Layout.fillWidth: true
                visible: wp.stage === "import"
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    text: "Paste your recovery mnemonic (12 or 24 words, space-separated)."
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    text: "Importing replaces the current app wallet on this device. The current wallet folder is moved to a timestamped backup first, not deleted. You will need its recovery phrase to use it again."
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cWarn
                    wrapMode: Text.Wrap
                }
                TextField {
                    id: importMnemonic
                    Layout.fillWidth: true
                    enabled: !wp.t.walletBusy
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cTan
                    placeholderText: "abandon about absent..."
                    wrapMode: Text.WordWrap
                    background: Rectangle { color: wp.t.cCard; border.color: wp.t.cHair; border.width: 1; radius: 4 }
                }
                CheckBox {
                    id: importConfirmBox
                    Layout.fillWidth: true
                    checked: wp.importConfirm
                    enabled: !wp.t.walletBusy
                    onToggled: wp.importConfirm = checked
                    contentItem: Text {
                        text: "I understand importing replaces the current app wallet (it is backed up first)."
                        font.family: wp.t.fSans
                        font.pixelSize: 12
                        color: wp.t.cMuted
                        wrapMode: Text.Wrap
                        leftPadding: importConfirmBox.indicator.width + 8
                        verticalAlignment: Text.AlignVCenter
                    }
                    indicator: Rectangle {
                        implicitWidth: 20
                        implicitHeight: 20
                        radius: 4
                        color: importConfirmBox.checked ? wp.t.cAccent : "transparent"
                        border.width: 1
                        border.color: importConfirmBox.checked ? wp.t.cAccent : wp.t.cBorder
                        Text {
                            anchors.centerIn: parent
                            visible: importConfirmBox.checked
                            text: "\u2713"
                            font.pixelSize: 13
                            color: wp.t.cOnAccent
                        }
                    }
                }
                RowLayout {
                    spacing: 10
                    PButton {
                        text: wp.t.walletBusy ? "Importing..." : "Import"
                        enabled: !wp.t.walletBusy && wp.importConfirm
                                 && importMnemonic.text.trim().length > 0
                        onClicked: wp.startImport()
                    }
                    GButton {
                        text: "Back"
                        enabled: !wp.t.walletBusy
                        onClicked: { wp.clearSecrets(); wp.resultMsg = ""; wp.stage = "intro" }
                    }
                }
            }
            // ---- finish setup (wallet exists, no primary yet) ----
            ColumnLayout {
                Layout.fillWidth: true
                visible: wp.stage === "finish"
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    text: wp.resultMsg
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cTan
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    text: "This wallet was saved on this device, but its primary account was never created, so it cannot be your registrar yet. Finish setup creates that account on the existing wallet; your recovery phrase does not change. The account then becomes your registrar."
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.accounts.length > 0
                    text: "Accounts already in this wallet: "
                          + wp.accounts.map(function(a) {
                                const labels = (a.labels && a.labels.length)
                                    ? a.labels.join(", ") + " " : ""
                                return labels + String(a.account_id_hex || "").substring(0, 10) + "..."
                            }).join(" · ")
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.balance.length > 0
                    text: wp.balance
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cMuted
                }
                RowLayout {
                    spacing: 10
                    PButton {
                        text: wp.t.walletBusy ? "Finishing setup..." : "Create primary account"
                        enabled: !wp.t.walletBusy
                        onClicked: wp.startFinish()
                    }
                    SButton {
                        text: "Show my wallet"
                        enabled: !wp.statusChecking
                        onClicked: wp.showMyWallet()
                    }
                    GButton {
                        text: "Close"
                        onClicked: wp.close()
                    }
                }
            }
            // ---- result / done ----
            ColumnLayout {
                Layout.fillWidth: true
                visible: wp.stage === "done"
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    text: wp.resultMsg
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.accountHex.length > 0 || wp.mnemonic.length > 0
                           ? wp.t.cGood : wp.t.cBrown
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.syncMsg.length > 0
                    text: wp.syncMsg
                    font.family: wp.t.fSans
                    font.pixelSize: 12
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.backupMsg.length > 0
                    text: wp.backupMsg
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cMuted
                    wrapMode: Text.Wrap
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.accountHex.length > 0
                    text: "ACCOUNT DETAILS"
                    font.family: wp.t.fSans
                    font.pixelSize: 11
                    font.letterSpacing: 1.2
                    color: wp.t.cMuted
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.accountHex.length > 0
                    text: "account id (hex)"
                    font.family: wp.t.fSans
                    font.pixelSize: 10
                    color: wp.t.cFaint
                }
                TextField {
                    Layout.fillWidth: true
                    visible: wp.accountHex.length > 0
                    readOnly: true
                    selectByMouse: true
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cTan
                    text: wp.accountHex
                    background: Rectangle { radius: 4; color: Qt.rgba(0,0,0,0.25); border.width: 1; border.color: wp.t.cHair }
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.accountB58.length > 0
                    text: "account id (base58 - what your wallet app shows)"
                    font.family: wp.t.fSans
                    font.pixelSize: 10
                    color: wp.t.cFaint
                }
                TextField {
                    Layout.fillWidth: true
                    visible: wp.accountB58.length > 0
                    readOnly: true
                    selectByMouse: true
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cTan
                    text: wp.accountB58
                    background: Rectangle { radius: 4; color: Qt.rgba(0,0,0,0.25); border.width: 1; border.color: wp.t.cHair }
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.balance.length > 0
                    text: wp.balance
                    font.family: wp.t.fMono
                    font.pixelSize: 11
                    color: wp.t.cMuted
                }
                Text {
                    Layout.fillWidth: true
                    visible: wp.mnemonic.length > 0
                    text: "Recovery mnemonic (WRITE IT DOWN - this is the only time it's shown):"
                    font.family: wp.t.fSans
                    font.pixelSize: 11
                    color: wp.t.cWarn
                    wrapMode: Text.Wrap
                }
                TextArea {
                    id: mnemonicField
                    Layout.fillWidth: true
                    Layout.preferredHeight: 64
                    visible: wp.mnemonic.length > 0
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextArea.Wrap
                    font.family: wp.t.fMono
                    font.pixelSize: 12
                    color: wp.t.cTan
                    text: wp.mnemonic
                    background: Rectangle { radius: 4; color: Qt.rgba(0,0,0,0.25); border.width: 1; border.color: wp.t.cHair }
                }
                RowLayout {
                    Layout.fillWidth: true
                    visible: wp.mnemonic.length > 0
                    spacing: 10
                    SButton {
                        text: "Copy mnemonic"
                        onClicked: {
                            mnemonicField.selectAll()
                            mnemonicField.copy()
                            mnemonicField.deselect()
                            wp.copiedMsg = "Copied. Store it somewhere safe, then clear your clipboard."
                        }
                    }
                    Text {
                        Layout.fillWidth: true
                        text: wp.copiedMsg
                        font.family: wp.t.fSans
                        font.pixelSize: 11
                        color: wp.t.cMuted
                        wrapMode: Text.Wrap
                    }
                }
                CheckBox {
                    id: mnemonicSavedBox
                    Layout.fillWidth: true
                    visible: wp.mnemonic.length > 0
                    checked: wp.mnemonicSaved
                    onToggled: wp.mnemonicSaved = checked
                    contentItem: Text {
                        text: "I saved my recovery mnemonic somewhere safe."
                        font.family: wp.t.fSans
                        font.pixelSize: 12
                        color: wp.t.cMuted
                        wrapMode: Text.Wrap
                        leftPadding: mnemonicSavedBox.indicator.width + 8
                        verticalAlignment: Text.AlignVCenter
                    }
                    indicator: Rectangle {
                        implicitWidth: 20
                        implicitHeight: 20
                        radius: 4
                        color: mnemonicSavedBox.checked ? wp.t.cAccent : "transparent"
                        border.width: 1
                        border.color: mnemonicSavedBox.checked ? wp.t.cAccent : wp.t.cBorder
                        Text {
                            anchors.centerIn: parent
                            visible: mnemonicSavedBox.checked
                            text: "\u2713"
                            font.pixelSize: 13
                            color: wp.t.cOnAccent
                        }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    PButton {
                        text: "Save + use this wallet"
                        visible: wp.accountHex.length > 0
                        enabled: wp.mnemonic.length === 0 || wp.mnemonicSaved
                        onClicked: {
                            wp.t.fillRegistrarFromAppWallet(wp.accountHex, true)
                            wp.close()
                        }
                    }
                    PButton {
                        text: wp.t.walletBusy ? "Finishing setup..." : "Finish wallet setup"
                        visible: wp.needsPrimary
                        enabled: !wp.t.walletBusy
                        onClicked: wp.startFinish()
                    }
                    SButton {
                        // Always available after a failure or when no
                        // account is showing: reads the wallet as it is
                        // now, so it can never dead-end.
                        text: "Show my wallet"
                        visible: wp.accountHex.length === 0 || wp.needsPrimary
                        enabled: !wp.statusChecking
                        onClicked: wp.showMyWallet()
                    }
                    SButton {
                        text: "Generate new"
                        visible: wp.accountHex.length === 0 && !wp.needsPrimary
                                 && wp.mnemonic.length === 0
                        enabled: !wp.t.walletBusy
                        onClicked: { wp.resultMsg = ""; wp.stage = "generate" }
                    }
                    SButton {
                        text: "Import from phrase"
                        visible: wp.accountHex.length === 0 && !wp.needsPrimary
                                 && wp.mnemonic.length === 0
                        enabled: !wp.t.walletBusy
                        onClicked: { wp.resultMsg = ""; wp.stage = "import" }
                    }
                    GButton {
                        text: "Close"
                        onClicked: wp.close()
                    }
                }
            }
            Item { Layout.fillWidth: true; Layout.fillHeight: true }
        }
    }

    // Output console — mono values on a deeper green.
    component OutputBox: Rectangle {
        id: box
        readonly property var t: root   // design tokens + app state
        property alias outputText: ta.text
        radius: box.t.rLg
        color: box.t.cConsole
        border.width: 1
        border.color: box.t.cHairSoft
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 12
            anchors.topMargin: 10
            spacing: 8
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Rectangle { width: 6; height: 6; radius: 3; color: box.t.cTeal }
                Text {
                    text: "OUTPUT"
                    font.family: box.t.fSans
                    font.pixelSize: 11
                    font.letterSpacing: 1.4
                    font.weight: Font.Medium
                    color: box.t.cMuted
                }
                Item { Layout.fillWidth: true }
            }
            // The output needs a real scroll view: the hosting page is a
            // Flickable that eats wheel events over plain TextAreas, so the
            // box gets a ScrollView that takes the wheel itself plus the
            // draggable console bar.
            ScrollView {
                id: outScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                ScrollBar.vertical: ConsoleScrollBar { }
                TextArea {
                    id: ta
                    width: outScroll.availableWidth
                    readOnly: true
                    wrapMode: TextArea.Wrap
                    font.family: box.t.fMono
                    font.pixelSize: 12
                    color: box.t.cTan
                    selectionColor: Qt.rgba(0.961, 0.961, 0.941, 0.22)
                    selectedTextColor: box.t.cTan
                    background: Item { }
                }
            }
        }
        Text {
            visible: ta.text.length === 0
            anchors.fill: parent
            anchors.margins: 14
            anchors.topMargin: 36
            text: "Nothing here yet. Run an operation above and its result prints in this console."
            font.family: box.t.fSans
            font.pixelSize: 12
            color: box.t.cFaint
            wrapMode: Text.Wrap
        }
    }

    component ConsoleScrollBar: ScrollBar {
        id: consoleScrollBarRoot
        readonly property var t: root   // design tokens + app state
        implicitWidth: 10
        background: Item { }
        contentItem: Rectangle {
            radius: 4
            color: parent.pressed ? Qt.rgba(0.961, 0.961, 0.941, 0.34)
                 : (parent.hovered ? Qt.rgba(0.961, 0.961, 0.941, 0.22)
                                   : Qt.rgba(0.961, 0.961, 0.941, 0.14))
            Behavior on color { ColorAnimation { duration: 150; easing.type: Easing.InOutQuad } }
        }
    }

    // =====================================================================
    //  Wallez wallet (WallezKit provider + connect modal)
    // =====================================================================

    Provider {
        id: wallet
        dappName: "OpenStreetMap on Logos"
        // Account read + propose only. No identity grants, no NFT or
        // proof capabilities: this app needs an account to register
        // from and, later, approvals for the transactions it builds.
        requestedCapabilities: ["AccountRead", "AccountPropose"]
        requestedGrants: []
        onConnected: root.applyWalletRegistrar()
        onAccountChanged: root.applyWalletRegistrar()
    }

    ConnectModal {
        id: connectModal
        provider: wallet
        allowProof: false
        allowNftRead: false
        allowNftTransfer: false
        allowIdentity: false
    }

    // No probe answer inside the window: treat Wallez as absent. The
    // re-probe keeps watching, so installing Wallez while this app is
    // open lights Connect up without a restart.
    Timer {
        id: wallezProbeTimeout
        interval: 5000
        repeat: false
        onTriggered: {
            if (root.wallezState === "checking")
                root.wallezState = "unavailable"
        }
    }
    Timer {
        interval: 20000
        repeat: true
        running: root.wallezState === "unavailable" && !root.walletConnected
        onTriggered: root.probeWallez()
    }

    // Install guidance for the greyed-out Connect state.
    Popup {
        id: wallezInstallPopup
        anchors.centerIn: parent
        width: Math.min(520, Math.max(320, root.width - 64))
        padding: root.sp5
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle {
            color: root.cSurface
            border.color: root.cBorder
            border.width: 1
            radius: root.rLg
        }
        ColumnLayout {
            anchors.fill: parent
            spacing: 12
            Text {
                Layout.fillWidth: true
                text: "Wallez is not installed"
                font.family: root.fSerif
                font.pixelSize: 18
                color: root.cInk
            }
            Text {
                Layout.fillWidth: true
                text: Journey.wallezInstallGuidance()
                font.family: root.fSans
                font.pixelSize: 12
                color: root.cMuted
                wrapMode: Text.Wrap
                lineHeight: 1.4
                lineHeightMode: Text.ProportionalHeight
            }
            Text {
                Layout.fillWidth: true
                text: "On Windows and Linux ARM64, Wallez is not published yet, so the built-in app wallet is the way to sign there. This app checks again every few seconds; once Wallez is installed and unlocked, Connect Wallez lights up on its own."
                font.family: root.fSans
                font.pixelSize: 12
                color: root.cMuted
                wrapMode: Text.Wrap
                lineHeight: 1.4
                lineHeightMode: Text.ProportionalHeight
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                PButton {
                    text: "Use app wallet"
                    tip: "No Wallez install needed: generate or import a wallet inside this app. It signs registrations itself."
                    onClicked: {
                        wallezInstallPopup.close()
                        walletPopup.open()
                    }
                }
                SButton {
                    text: "Check again"
                    tip: "Probe for the Wallez module again now."
                    onClicked: root.probeWallez()
                }
                Item { Layout.fillWidth: true }
                GButton {
                    text: "Close"
                    onClicked: wallezInstallPopup.close()
                }
            }
        }
    }

    // =====================================================================
    //  Page
    // =====================================================================

    Rectangle {
        anchors.fill: parent
        color: root.cCanvas
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: root.width < 900 ? root.sp4 : root.sp8
        anchors.rightMargin: root.width < 900 ? root.sp4 : root.sp8
        anchors.topMargin: root.sp5
        anchors.bottomMargin: root.sp4
        spacing: root.sp4

        // ---- Header: logo, title, live chips ----
        RowLayout {
            Layout.fillWidth: true
            spacing: root.sp4
            Image {
                source: "logo.png"
                Layout.preferredWidth: 52
                Layout.preferredHeight: 52
                Layout.alignment: Qt.AlignVCenter
                fillMode: Image.PreserveAspectFit
                smooth: true
            }
            ColumnLayout {
                spacing: 2
                Layout.fillWidth: true
                Text {
                    Layout.fillWidth: true
                    text: "OpenStreetMap on Logos"
                    font.family: root.fSerif
                    font.pixelSize: root.tDisplay
                    font.letterSpacing: -0.3
                    color: root.cInk
                    elide: Text.ElideRight
                }
                Text {
                    Layout.fillWidth: true
                    text: "Regional OSM extracts on Logos Storage, registered on-chain."
                    font.family: root.fSans
                    font.pixelSize: root.tSmall
                    color: root.cMuted
                    elide: Text.ElideRight
                }
            }
            Item { Layout.fillWidth: true }
            Rectangle {
                Layout.alignment: Qt.AlignVCenter
                radius: root.rPill
                color: Qt.rgba(0.776, 0.922, 0.969, 0.06)
                border.width: 1
                border.color: Qt.rgba(0.776, 0.922, 0.969, 0.30)
                implicitHeight: 36
                implicitWidth: coreRow.implicitWidth + 24
                RowLayout {
                    id: coreRow
                    anchors.centerIn: parent
                    spacing: 10
                    Text {
                        text: "CORE"
                        font.family: root.fSans
                        font.pixelSize: 11
                        font.letterSpacing: 1.4
                        font.weight: Font.Medium
                        color: Qt.rgba(0.776, 0.922, 0.969, 0.75)
                    }
                    Text {
                        // Compact: the version from the core's version JSON,
                        // not the raw JSON (hover shows the full payload).
                        text: {
                            const v = root.coreVersion()
                            return v.length ? "✓ v" + v : "-"
                        }
                        font.family: root.fMono
                        font.pixelSize: 11
                        color: root.cTan
                        elide: Text.ElideRight
                        Layout.maximumWidth: 380
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runDiscover()
                    ToolTip.visible: containsMouse
                    ToolTip.text: root.osmVersion.length
                                   ? root.osmVersion
                                   : "core not loaded - click to re-run the Geofabrik cross-check"
                    ToolTip.delay: 300
                    hoverEnabled: true
                }
            }

            // ---- Regions availability chip (auto-discover; click to refresh) ----
            Rectangle {
                id: regionsChip
                objectName: "regionsChip"
                Layout.alignment: Qt.AlignVCenter
                radius: root.rPill
                color: Qt.rgba(0.961, 0.890, 0.788, 0.06)
                border.width: 1
                border.color: Qt.rgba(0.961, 0.890, 0.788, 0.30)
                implicitHeight: 36
                implicitWidth: regionsChipRow.implicitWidth + 24
                RowLayout {
                    id: regionsChipRow
                    anchors.centerIn: parent
                    spacing: 10
                    Text {
                        text: "REGIONS"
                        font.family: root.fSans
                        font.pixelSize: 11
                        font.letterSpacing: 1.4
                        font.weight: Font.Medium
                        color: Qt.rgba(0.961, 0.890, 0.788, 0.75)
                    }
                    Text {
                        text: {
                            if (root.discoverState === "pending") return "checking…"
                            if (root.discoverState === "error") {
                                // Registry reads can succeed while the
                                // Geofabrik cross-check fails; do not call
                                // the regions unavailable when lookup_bulk
                                // already returned their statuses.
                                const known = Object.keys(root.regionStatuses).length
                                if (known > 0) return known + "/" + root.regionsTotal
                                return "unavailable"
                            }
                            return root.regionsAvailable + "/" + root.regionsTotal
                        }
                        font.family: root.fMono
                        font.pixelSize: 11
                        color: root.discoverState === "error"
                               && Object.keys(root.regionStatuses).length === 0
                               ? root.cBrown : root.cTan
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runDiscover()
                    ToolTip.visible: containsMouse
                    ToolTip.text: root.discoverState === "error" ? root.discoverError : "Live Geofabrik cross-check - click to refresh"
                    hoverEnabled: true
                }
            }
            Rectangle {
                id: tasksChip
                objectName: "tasksChip"
                Layout.alignment: Qt.AlignVCenter
                radius: root.rPill
                color: Qt.rgba(0.961, 0.827, 0.157, 0.05)
                border.width: 1
                border.color: Qt.rgba(0.961, 0.827, 0.157, 0.30)
                implicitHeight: 36
                implicitWidth: tasksChipRow.implicitWidth + 24
                RowLayout {
                    id: tasksChipRow
                    anchors.centerIn: parent
                    spacing: 10
                    Text {
                        text: "TASKS"
                        font.family: root.fSans
                        font.pixelSize: 11
                        font.letterSpacing: 1.4
                        font.weight: Font.Medium
                        color: Qt.rgba(0.961, 0.827, 0.157, 0.75)
                    }
                    Text {
                        text: "◐"
                        font.pixelSize: 12
                        color: root.runningTasks > 0 ? root.cAccent : root.cMuted
                    }
                    Text {
                        text: root.tasksChipText
                        font.family: root.fMono
                        font.pixelSize: 11
                        color: root.tasksErrorCount > 0 ? root.cBrown : root.cTan
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: tasksPanel.opened ? tasksPanel.close() : tasksPanel.open()
                    ToolTip.visible: containsMouse
                    ToolTip.text: "Ongoing tasks - every op the app fires, with its result"
                    hoverEnabled: true
                }
                Popup {
                    id: tasksPanel
                    x: tasksChip.width - width
                    // Open DOWNWARD: the chip lives in the header near the
                    // top of the window, so the picker's upward placement
                    // would fly off-screen.
                    y: tasksChip.height + 8
                    width: Math.min(440, Math.max(320, root.width - 64))
                    height: 380
                    padding: 1
        enter: Transition {
                NumberAnimation { property: "opacity"; from: 0; to: 1; duration: root.motionMed; easing.type: Easing.OutCubic }
                NumberAnimation { property: "scale"; from: 0.98; to: 1; duration: root.motionMed; easing.type: Easing.OutCubic }
            }
            exit: Transition {
                NumberAnimation { property: "opacity"; from: 1; to: 0; duration: root.motionFast; easing.type: Easing.OutCubic }
            }
    
                    background: Rectangle {
                        radius: root.rLg
                        color: root.cSurface
                        border.width: 1
                        border.color: root.cBorder
                    }
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: root.sp3
                        spacing: root.sp2
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: root.sp2
                            Rectangle { width: 6; height: 6; radius: 3; color: root.cTeal }
                            Text {
                                text: "TASKS"
                                font.family: root.fSans
                                font.pixelSize: 11
                                font.letterSpacing: 1.4
                                font.weight: Font.Medium
                                color: root.cMuted
                            }
                            Item { Layout.fillWidth: true }
                            GButton {
                                // Stops the host loop and job polling, drops
                                // every row, and clears the core's running-job
                                // registry so the cleared work is no longer
                                // tracked and a new identical action can start
                                // immediately.
                                text: "Clear"
                                onClicked: root.clearTasks()
                                ToolTip.visible: hovered
                                ToolTip.text: "Stop running tasks (client + core) and clear the list - safe to start the same action fresh"
                            }
                            Text {
                                text: root.tasks.length + " tracked"
                                font.family: root.fSans
                                font.pixelSize: 10
                                color: root.cMuted
                            }
                        }
                        Item {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            ListView {
                                id: taskList
                                anchors.fill: parent
                                clip: true
                                ScrollBar.vertical: ConsoleScrollBar { }
                                // newest first, so the running rows stay on top
                                model: root.tasks.slice().reverse()
                                delegate: Rectangle {
                                    width: taskList.width
                                    // Tall enough for a wrapped error (up to 3
                                    // lines); the summary Text's
                                    // implicitHeight drives the row so long
                                    // messages aren't clipped.
                                    height: modelData.summary.length > 0
                                            ? Math.max(52, taskCol.implicitHeight + 14)
                                            : 36
                                    color: taskMouse.containsMouse ? root.cPanelHi : "transparent"
                                    ColumnLayout {
                                        id: taskCol
                                        anchors.fill: parent
                                        anchors.leftMargin: 10
                                        anchors.rightMargin: 10
                                        anchors.topMargin: 7
                                        anchors.bottomMargin: 7
                                        spacing: 2
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 8
                                            Text {
                                                text: modelData.state === "running" ? "◐"
                                                     : (modelData.state === "error" ? "✕" : "✓")
                                                font.pixelSize: 12
                                                color: modelData.state === "running" ? root.cAccent
                                                     : (modelData.state === "error" ? root.cBrown : root.cTeal)
                                            }
                                            Text {
                                                text: modelData.label
                                                font.family: root.fSans
                                                font.pixelSize: 12
                                                color: modelData.state === "error" ? root.cTan : root.cInk
                                                Layout.fillWidth: true
                                                elide: Text.ElideRight
                                            }
                                            Text {
                                                // Running rows tick: the shared 1s
                                                // timer bumps taskTick, which this
                                                // binding depends on.
                                                text: {
                                                    if (modelData.state !== "running") return ""
                                                    root.taskTick
                                                    return root.fmtElapsed(modelData.startedAt)
                                                }
                                                font.family: root.fMono
                                                font.pixelSize: 11
                                                color: root.cMuted
                                            }
                                        }
                                        Text {
                                            visible: modelData.summary.length > 0
                                            text: modelData.summary
                                            font.family: root.fMono
                                            font.pixelSize: 11
                                            color: modelData.state === "error" ? root.cBrown : root.cMuted
                                            Layout.fillWidth: true
                                            // Wrap long summaries (error messages can be a
                                            // full sentence) instead of eliding them off the
                                            // right edge — the panel scrolls vertically, not
                                            // horizontally, so a clipped one-liner was
                                            // unreadable. Full text also in the tooltip.
                                            wrapMode: Text.Wrap
                                            maximumLineCount: 3
                                            elide: Text.ElideRight
                                            ToolTip.visible: taskMouse.containsMouse && modelData.summary.length > 0
                                            ToolTip.delay: 300
                                            ToolTip.text: modelData.summary
                                        }
                                    }
                                    Rectangle {
                                        anchors.bottom: parent.bottom
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        height: 1
                                        color: root.cHairSoft
                                        visible: index < taskList.count - 1
                                    }
                                    MouseArea {
                                        id: taskMouse
                                        anchors.fill: parent
                                        hoverEnabled: true
                                    }
                                }
                            }
                            Text {
                                visible: root.tasks.length === 0
                                anchors.centerIn: parent
                                text: "No tasks yet - every op the app fires\nshows up here with its result."
                                horizontalAlignment: Text.AlignHCenter
                                font.family: root.fSans
                                font.pixelSize: 12
                                color: root.cFaint
                            }
                        }
                    }
                }
            }
        }

        // ---- Wallet connection status (plain language, always visible) ----
        RowLayout {
            Layout.fillWidth: true
            spacing: 12
            // App-styled connect control. WallezKit's ConnectButton
            // hardcodes its own blue theme (Theme.qml is readonly with
            // no injection point, and its button text shares
            // textPrimary with the modal, so a palette swap alone
            // cannot put dark text on the yellow accent). This keeps
            // the kit Provider/ConnectModal flow and renders the
            // button in the app theme: PButton yellow when
            // disconnected, connected pill + teal-outline Disconnect.
            // Wallez present: Connect is the yellow primary.
            PButton {
                visible: !root.walletConnected && root.wallezAvailable
                text: wallet.isConnecting ? "Connecting..." : "Connect Wallez"
                tip: "Connect your Wallez account. It becomes the registrar, and registration approvals go to Wallez."
                enabled: !wallet.isConnecting
                onClicked: connectModal.open()
            }
            // Wallez absent (or not yet proven present): greyed out and
            // labelled as such, never an active Connect that can only
            // fail. The guidance action sits next to it because a
            // disabled button shows no tooltip.
            PButton {
                visible: !root.walletConnected && !root.wallezAvailable
                text: root.wallezState === "checking" ? "Checking Wallez..." : "Wallez not installed"
                tip: Journey.wallezInstallGuidance()
                enabled: false
            }
            SButton {
                visible: !root.walletConnected && root.wallezState === "unavailable"
                text: "How to install"
                tip: "Where to get Wallez, and what to do on platforms it is not published for."
                onClicked: wallezInstallPopup.open()
            }
            // The app wallet is primary exactly when Wallez is not
            // there to connect to.
            PButton {
                visible: !root.walletConnected && !root.wallezAvailable
                text: "Use app wallet"
                tip: "No Wallez install needed: generate or import a wallet inside this app. It signs registrations itself."
                onClicked: walletPopup.open()
            }
            SButton {
                visible: !root.walletConnected && root.wallezAvailable
                text: "Use app wallet"
                tip: "No Wallez install needed: generate or import a wallet inside this app. It signs registrations itself. Connect Wallez instead if you want approvals in your wallet app."
                onClicked: walletPopup.open()
            }
            RowLayout {
                visible: root.walletConnected
                spacing: 8
                Rectangle {
                    implicitHeight: root.hit
                    implicitWidth: connectedRow.implicitWidth + 24
                    radius: root.rPill
                    color: root.cPanel
                    border.width: 1
                    border.color: root.cHair
                    RowLayout {
                        id: connectedRow
                        anchors.centerIn: parent
                        spacing: 7
                        Rectangle {
                            width: 7; height: 7; radius: 4
                            color: root.cGood
                        }
                        Text {
                            text: root.shortAddress(root.walletAddress)
                            font.family: root.fMono
                            font.pixelSize: 12
                            color: root.cInk
                        }
                    }
                }
                SButton {
                    text: "Disconnect"
                    tip: "Disconnect Wallez. The registrar field becomes editable again and the app wallet signs."
                    onClicked: wallet.disconnect()
                }
            }
            Text {
                Layout.fillWidth: true
                text: root.statusLineText
                font.family: root.fSans
                font.pixelSize: 12
                color: root.walletConnected ? root.cGood : root.cMuted
                elide: Text.ElideRight
                ToolTip.visible: statusMouse.containsMouse
                ToolTip.text: root.statusLineText
                MouseArea { id: statusMouse; anchors.fill: parent; hoverEnabled: true }
            }
            SButton {
                text: "Claim faucet top-up"
                tip: "Ask the faucet for a small balance top-up so this registrar account can pay its first registration fee. One claim per account per day, only while the balance is low."
                enabled: registrar.text.trim().length === 64
                onClicked: root.call("faucet_claim", { registrar_hex: registrar.text.trim() })
            }
        }

        // ---- Module error banner ----
        Banner {
            visible: root.lastErr.length > 0
            tone: "error"
            title: "MODULE ERROR"
            body: root.lastErr
        }

        // ---- Tabs: one sliding indicator under the active label ----
        Item {
            id: tabBar
            Layout.fillWidth: true
            implicitHeight: root.hit + 8
            RowLayout {
                id: tabRow
                anchors.top: parent.top
                anchors.left: parent.left
                spacing: root.sp2
                TabBtn { id: tab0; tabIndex: 0; label: "Fetch / Registrar" }
                TabBtn { id: tab1; tabIndex: 1; label: "Regions" }
                TabBtn { id: tab2; tabIndex: 2; label: "Consumer" }
                TabBtn { id: tab4; tabIndex: 4; label: "Guide" }
            }
            Rectangle {
                anchors.bottom: parent.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                height: 1
                color: root.cHair
            }
            Rectangle {
                id: tabIndicator
                readonly property Item activeTab: root.currentTab === 0 ? tab0
                    : root.currentTab === 1 ? tab1
                    : root.currentTab === 2 ? tab2 : tab4
                anchors.bottom: parent.bottom
                height: 2
                radius: 1
                color: root.cAccent
                x: activeTab.x + root.sp3
                width: Math.max(0, activeTab.width - root.sp6)
                Behavior on x { NumberAnimation { duration: root.motionMed; easing.type: Easing.OutCubic } }
                Behavior on width { NumberAnimation { duration: root.motionMed; easing.type: Easing.OutCubic } }
            }
        }

        // Tab pages. Anchored to fill (StackLayout/ScrollView sizing is not
        // reliable here); only the visible page is laid out.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            // ============ HOST / REGISTRAR ============
            Flickable {
                id: hostFlick
                anchors.fill: parent
                visible: root.currentTab === 0
                clip: true
                contentWidth: width
                contentHeight: hostCol.implicitHeight
                ScrollBar.vertical: ConsoleScrollBar { }

                ColumnLayout {
                    id: hostCol
                    // kept clear of the overlay scrollbar
                    width: hostFlick.width - 24
                    spacing: root.sp4

                    // -- Open (config) --
                    // Auto-collapses once the auto-open succeeds (see the
                    // open arm in onOpResult); a failed open leaves it open.
                    Section {
                        id: secConnect
                        objectName: "secConnect"
                        numeral: "01"
                        heading: "Connect"
                        Hint {
                            text: "Step 1 of 3: connect. Connect Wallez above, or use the built-in app wallet, and the registrar fills itself. Storage is found automatically: your local node when it answers, otherwise the public read-only node for downloads. Endpoints live in advanced settings."
                        }
                        Text {
                            Layout.fillWidth: true
                            visible: root.storageMessage.length > 0
                            text: root.storageMessage
                            font.family: root.fSans
                            font.pixelSize: 12
                            color: root.storageReach === "fail" ? root.cWarn : root.cMuted
                            wrapMode: Text.Wrap
                        }
                        GridLayout {
                            columns: 2
                            Layout.fillWidth: true
                            columnSpacing: 16
                            rowSpacing: 12
                            FieldCell {
                                label: "REGISTRAR (HEX, 32B)"
                                info: "A registrar is the public ID of the account that files registrations - anyone can be one. With Wallez, the app never sees private keys: it builds the transaction and Wallez approves and signs it. With the built-in app wallet, the keys live in a wallet file on this device and the app signs itself."
                                caption: {
                                    if (root.walletConnected)
                                        return "From your connected Wallez account (" + root.shortAddress(root.walletAddress) + "). Anchoring asks Wallez to approve each registration."
                                    const t = registrar.text.trim()
                                    if (t.length === 0)
                                        return "Connect Wallez above, use the app wallet (Setup wallet below), or paste an account ID (64 hex characters) from your wallet app."
                                    return /^[0-9a-fA-F]{64}$/.test(t)
                                           ? "✓ 64 hex characters"
                                           : "needs 64 hex characters"
                                }
                                captionColor: {
                                    const t = registrar.text.trim()
                                    if (t.length === 0) return root.cMuted
                                    return /^[0-9a-fA-F]{64}$/.test(t) ? root.cGood : root.cWarn
                                }
                                PersistField {
                                    id: registrar
                                    enabled: !root.walletConnected
                                    opacity: root.walletConnected ? 0.55 : 1.0
                                    placeholderText: "registrar account id"
                                    validation: {
                                        const t = registrar.text.trim()
                                        if (t.length === 0) return "none"
                                        return /^[0-9a-fA-F]{64}$/.test(t) ? "valid" : "invalid"
                                    }
                                }
                                SButton {
                                    visible: !root.walletConnected
                                    text: "Setup wallet"
                                    tip: "Generate a new LEZ wallet or import one from a recovery phrase. A wallet holds the account that signs your region registrations on-chain."
                                    onClicked: walletPopup.open()
                                }
                            }
                            FieldCell {
                                label: "CACHE DIR"
                                info: "The local folder that holds your downloaded .osm.pbf files and catalog.json (the list of regions this machine has hosted/imported). Each machine keeps its own catalog."
                                caption: (cacheDir.text.length === 0
                                          || cacheDir.text === "osm-cache")
                                         ? "Where downloaded map files are kept on disk."
                                         : ""
                                PersistField { id: cacheDir; text: "osm-cache" }
                            }
                        }
                        SButton {
                            text: root.showAdvanced ? "Hide advanced settings" : "Advanced settings"
                            tip: "Storage, public-node, faucet, and Geofabrik endpoints. Most people never need these: storage is detected automatically."
                            onClicked: root.showAdvanced = !root.showAdvanced
                        }
                        GridLayout {
                            columns: 2
                            Layout.fillWidth: true
                            columnSpacing: 16
                            rowSpacing: 12
                            visible: root.showAdvanced
                            FieldCell {
                                label: "STORAGE (CODEX) URL"
                                info: "Leave empty to auto-detect: your local Logos Storage node when it answers, otherwise the public node for reads. Set a URL only to pin a specific node."
                                dot: root.storageReach === "ok" ? "ok"
                                   : (root.storageReach === "fail" ? "down" : "")
                                caption: storageUrl.text.length === 0
                                         ? "Empty = auto-detect local node, then public fallback."
                                         : "Pinned endpoint; clear it to return to auto-detect."
                                PersistField { id: storageUrl; text: "" }
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    SButton {
                                        text: "probe"
                                        tip: "Check storage now: detects the local node or public fallback and, when a writable node answers, stores and reads back a tiny test blob."
                                        onClicked: root.call("probe_storage", {})
                                    }
                                    SButton {
                                        text: "auto-detect"
                                        tip: "Clear the pinned endpoint and detect storage automatically."
                                        onClicked: { storageUrl.text = ""; storageUrl.showSaved() }
                                    }
                                }
                            }
                            FieldCell {
                                label: "PUBLIC STORAGE URL"
                                info: "Read-only public Logos Storage endpoint used for downloads when no local node answers. Hosting still stores bytes on your own node."
                                caption: publicStorageUrl.text.length === 0
                                         ? "Not configured yet; reads need your local node."
                                         : "Reads fall back here when no local node answers."
                                PersistField { id: publicStorageUrl; text: "" }
                            }
                            FieldCell {
                                label: "FAUCET URL"
                                info: "Registrar top-up service. It pays one small claim per account per day while the balance is low. The faucet wallet lives in the service, never in this app."
                                caption: faucetUrl.text.length === 0
                                         ? "Faucet disabled. Restore the hosted default or paste another faucet URL to re-enable."
                                         : "Hosted default ships with the app; edit to use another faucet, clear to disable."
                                PersistField { id: faucetUrl; text: "" }
                                SButton {
                                    text: "check faucet"
                                    tip: "Ask the faucet service whether it can pay claims right now."
                                    onClicked: root.call("faucet_status", {})
                                }
                            }
                            FieldCell {
                                label: "GEOFABRIK BASE URL"
                                info: "Where raw map data downloads from. Geofabrik is the public source of OpenStreetMap regional extracts. Change only if you're using a mirror."
                                caption: (geofabrikUrl.text.length === 0
                                          || geofabrikUrl.text === "https://download.geofabrik.de")
                                         ? "Where map data downloads from. The default is the public source."
                                         : ""
                                PersistField { id: geofabrikUrl; text: "https://download.geofabrik.de" }
                            }
                        }
                        RowLayout {
                            spacing: 12
                            SButton {
                                text: "List regions"
                                tip: "Queries Geofabrik for the full set of available regions and their download sizes (refreshes the picker)."
                                onClicked: root.call("regions")
                            }
                            Item { Layout.fillWidth: true }
                        }
                    }

                    // -- Fetch --
                    Section {
                        id: secHost
                        numeral: "02"
                        heading: "Fetch"
                        Hint {
                            text: "Step 2 of 3: pick regions and fetch them. Each download is checked against Geofabrik's published checksum, then stored on Logos Storage. Step 3, anchoring on-chain, appears here when a fetch finishes."
                        }

                    // Selected regions as pinned chips; click to remove.
                    Flow {
                        id: selectedChips
                        Layout.fillWidth: true
                        spacing: root.sp2
                        visible: root.selectedRegions.length > 0
                        Repeater {
                            model: root.selectedRegions
                            delegate: RegionChip {
                                label: modelData
                                onRemoved: root.toggleRegion(modelData)
                            }
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 12

                        // The picker button + the shared region popup.
                        SButton {
                            id: hostPickBtn
                            Layout.alignment: Qt.AlignBottom
                            text: (root.selectedRegions.length === 0)
                                  ? (root.sizesLoading ? "Select regions  (sizes loading…)" : "Select regions ▾")
                                  : (root.selectedRegions.length + " selected ▾")
                            tip: "Pick one or more regions to fetch. The count and total size update as you select."
                            onClicked: hostPicker.open()
                            RegionPickPopup {
                                id: hostPicker
                                anchorItem: hostPickBtn
                                selection: root.selectedRegions
                                onPicked: function(path) { root.toggleRegion(path) }
                            }
                        }
                        Item { Layout.fillWidth: true }
                    }

                    // Actions + cumulative estimates. Each fires the
                    // sequential host loop (single-region `host` ops, one at
                    // a time — see startHostRun) with exactly the region list
                    // its label computes.
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 12
                        PButton {
                            Layout.alignment: Qt.AlignBottom
                            enabled: root.selectedRegions.length > 0 && !root.hostLoopActive && !root.longJobBusy
                            text: {
                                const sel = root.selectedRegions
                                const bytes = root.bytesOf(sel)
                                return "Fetch selected  (" + sel.length + " · " +
                                       (bytes ? root.fmtBytes(bytes) : "-") + ")"
                            }
                            tip: "Downloads each selected region from Geofabrik, verifies it, and stores it on Logos Storage - hosting it for everyone. Runs one at a time in the background (the heavy lifting)."
                            onClicked: root.startHostRun(root.selectedRegions)
                        }
                        SButton {
                            Layout.alignment: Qt.AlignBottom
                            enabled: root.selectedRegions.length > 0 && !root.hostLoopActive && !root.longJobBusy
                            text: {
                                const all = root.regionList.map(g => g.path)
                                const keep = all.filter(p => root.selectedRegions.indexOf(p) < 0)
                                const bytes = root.bytesOf(keep)
                                return "Fetch all except selected  (" + keep.length +
                                       (bytes ? " · " + root.fmtBytes(bytes) : "") + ")"
                            }
                            tip: "Fetches every region EXCEPT the ones you selected - handy for hosting a whole continent minus what you already have."
                            onClicked: root.startHostRun(
                                root.regionList.map(g => g.path)
                                    .filter(p => root.selectedRegions.indexOf(p) < 0))
                        }
                        SButton {
                            Layout.alignment: Qt.AlignBottom
                            enabled: !root.hostLoopActive && !root.longJobBusy
                            text: {
                                const all = root.regionList.map(g => g.path)
                                const todo = all.filter(p => root.hostedRegions.indexOf(p) < 0)
                                const bytes = root.bytesOf(todo)
                                return "Fetch all  (" + todo.length + " new · " +
                                       (bytes ? root.fmtBytes(bytes) : "-") + ")"
                            }
                            tip: "Fetches every region you haven't hosted yet (skips ones already in your catalog). Big total - expect a long run."
                            onClicked: root.startHostRun(
                                root.regionList.map(g => g.path)
                                    .filter(p => root.hostedRegions.indexOf(p) < 0))
                        }
                    }

                    // Live progress while a fetch run is going: regions
                    // done of total, plus the region in flight. Fixed
                    // height, so the card below never jumps.
                    ProgressTrack {
                        visible: root.hostLoopActive
                        fraction: root.hostTotal > 0
                                  ? root.hostDoneCount / root.hostTotal : -1
                        label: root.hostLoopActive
                               ? "Fetching " + root.hostDoneCount + " of " + root.hostTotal
                                 + (root.hostCurrent.length ? "  ·  " + root.hostCurrent : "")
                                 + "  ·  " + root.fmtBytes(root.hostBytes) + " stored so far"
                               : ""
                    }

                    // Finish on-chain: a fetch puts bytes on your device +
                    // storage node, NOT on the chain. Anchoring records
                    // the mirror in the registry: Wallez approval when
                    // connected, the embedded app wallet otherwise. One
                    // batch transaction per 24 regions, verified by
                    // reading the registry back.
                    Rectangle {
                        Layout.fillWidth: true
                        visible: root.lastRunPending.length > 0
                        color: Qt.rgba(0.776, 0.922, 0.969, 0.08)
                        border.width: 1
                        border.color: Qt.rgba(0.776, 0.922, 0.969, 0.28)
                        radius: root.rLg
                        implicitHeight: cardCol.implicitHeight + 20
                        ColumnLayout {
                            id: cardCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.margins: 12
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 8
                            Text {
                                Layout.fillWidth: true
                                text: "Step 3 of 3: finish on-chain - " + root.lastRunPending.length
                                      + (root.lastRunPending.length > 1 ? " regions" : " region")
                                      + " fetched but not registered"
                                font.family: root.fSerif
                                font.pixelSize: 14
                                color: root.cInk
                                wrapMode: Text.Wrap
                            }
                            Text {
                                Layout.fillWidth: true
                                text: root.walletConnected
                                      ? "Fetching stored the bytes on your device and storage node. Anchor them to record your mirror in the on-chain registry: Wallez will ask you to approve the registration. Dismiss if you only wanted the files."
                                      : "Fetching stored the bytes on your device and storage node. Anchor them to record your mirror in the on-chain registry with the app wallet, or connect Wallez above to approve there instead. Dismiss if you only wanted the files."
                                font.family: root.fSans
                                font.pixelSize: 11
                                color: root.cMuted
                                wrapMode: Text.Wrap
                                lineHeight: 1.4
                                lineHeightMode: Text.ProportionalHeight
                            }
                            Text {
                                Layout.fillWidth: true
                                text: root.lastRunPending.join(", ")
                                font.family: root.fMono
                                font.pixelSize: 11
                                color: root.cTan
                                wrapMode: Text.Wrap
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12
                                Item { Layout.fillWidth: true }
                                SButton {
                                    text: "re-check registry"
                                    tip: "Re-reads the on-chain registry for these regions."
                                    onClicked: root.call("lookup_bulk", {
                                        regions: root.lastRunPending.join(",")
                                    })
                                }
                                GButton {
                                    text: "dismiss"
                                    tip: "Hide this card - the fetched regions stay on your device + storage node."
                                    onClicked: root.lastRunPending = []
                                }
                                PButton {
                                    text: root.walletConnected ? "Anchor in Wallez" : "Anchor with app wallet"
                                    tip: root.walletConnected
                                         ? "Builds the registration and asks Wallez to approve it. Your keys stay in Wallez."
                                         : "Signs the registration with the embedded app wallet (~/.logos-osm/wallet/). Connect Wallez to approve there instead."
                                    enabled: root.lastRunPending.length > 0
                                             && registrar.text.trim().length === 64
                                             && root.anchorCurrent === null
                                    onClicked: root.startAnchoring(root.lastRunPending.slice())
                                }
                            }
                        }
                    }
                    }
                    // -- Output --
                    OutputBox {
                        id: out
                        Layout.fillWidth: true
                        Layout.preferredHeight: 260
                        Layout.bottomMargin: 8
                    }
                }
            }

            // ============ REGIONS ============
            // The closed set with each region's on-chain status. The set is
            // static (the prize froze it); the statuses come from one bulk
            // registry read (lookup_bulk) — cached in the state file, so the
            // badges often render before any network call — and clicking a
            // row still reads the full registry entry from the chain.
            ColumnLayout {
                anchors.fill: parent
                anchors.rightMargin: 24   // match the scrollable tabs' gutter
                visible: root.currentTab === 1
                spacing: 16

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 16
                    Text {
                        text: "Region set"
                        font.family: root.fSerif
                        font.pixelSize: 19
                        font.letterSpacing: -0.2
                        color: root.cInk
                    }
                    Text {
                        text: regionModel.count + " in the set"
                              + (root.registeredShown() > 0
                                 ? " · " + root.registeredShown() + " registered" : "")
                        font.family: root.fMono
                        font.pixelSize: 11
                        color: root.cMuted
                        Layout.alignment: Qt.AlignBottom
                        Layout.bottomMargin: 2
                    }
                    Item { Layout.fillWidth: true }
                    SButton {
                        text: "Re-check"
                        tip: "Re-reads the on-chain registry for every cataloged region - refreshes the registered/not-registered badges across the table."
                        onClicked: root.call("lookup_bulk", {})
                    }
                    PButton {
                        text: "List regions"
                        tip: "Queries Geofabrik for the full set of available regions and their sizes (refreshes the picker and the table)."
                        onClicked: root.call("regions")
                    }
                }

                // Filter (segmented) + sort (segmented) + search.
                RowLayout {
                    Layout.fillWidth: true
                    spacing: root.sp2
                    Repeater {
                        model: [ { id: "all", label: "All" },
                                 { id: "registered", label: "Registered" },
                                 { id: "not", label: "Not registered" } ]
                        delegate: SegBtn {
                            label: modelData.label
                            active: root.regionFilter === modelData.id
                            onClicked: root.setRegionFilter(modelData.id)
                        }
                    }
                    Item { Layout.fillWidth: true }
                    Text {
                        text: "Sort"
                        font.family: root.fSans
                        font.pixelSize: root.tCaption
                        color: root.cFaint
                        Layout.alignment: Qt.AlignVCenter
                    }
                    Repeater {
                        model: [ { id: "registered", label: "Registered first" },
                                 { id: "name", label: "Name" },
                                 { id: "size", label: "Size" } ]
                        delegate: SegBtn {
                            label: modelData.label
                            active: root.regionSort === modelData.id
                            onClicked: root.setRegionSort(modelData.id)
                        }
                    }
                    MonoField {
                        Layout.preferredWidth: 200
                        Layout.fillWidth: false
                        implicitHeight: 36
                        font.pixelSize: root.tCaption
                        placeholderText: "Search regions..."
                        onTextChanged: {
                            root.regionSearch = text
                            root.rebuildRegionModel()
                        }
                    }
                }

                Hint {
                    text: "One bulk registry read fills the badges (cached between visits; Re-check refreshes it). Mirrors are copies other people host; registrars are the accounts that filed them. Click a row to print the full registry entry."
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    radius: root.rLg
                    color: root.cSurface
                    border.width: 1
                    border.color: root.cHairSoft
                    clip: true

                    // Loading / empty states, distinct from each other.
                    ColumnLayout {
                        visible: regionModel.count === 0
                        anchors.centerIn: parent
                        width: Math.min(parent.width - 64, 440)
                        spacing: root.sp3
                        ProgressTrack {
                            visible: root.sizesLoading || root.discoverState === "pending"
                            fraction: -1
                            label: ""
                        }
                        Text {
                            Layout.fillWidth: true
                            text: root.sizesLoading || root.discoverState === "pending"
                                  ? "Loading regions..."
                                  : root.regionSearch.trim().length > 0
                                    ? "No region matches \"" + root.regionSearch.trim() + "\"."
                                    : "No regions loaded yet.\nPress List regions to load the full set."
                            horizontalAlignment: Text.AlignHCenter
                            font.family: root.fSans
                            font.pixelSize: root.tSmall
                            lineHeight: 1.6
                            lineHeightMode: Text.ProportionalHeight
                            color: root.cMuted
                            wrapMode: Text.Wrap
                        }
                    }

                    ColumnLayout {
                        anchors.fill: parent
                        spacing: 0

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.leftMargin: root.sp4
                            Layout.rightMargin: root.sp4
                            Layout.topMargin: root.sp3
                            Layout.bottomMargin: root.sp2
                            spacing: root.sp3
                            Item { Layout.preferredWidth: 8 }
                            Text {
                                text: "REGION"
                                font.family: root.fSans
                                font.pixelSize: root.tCaption
                                font.letterSpacing: 1.0
                                font.weight: Font.Medium
                                color: root.cMuted
                                Layout.fillWidth: true
                            }
                            Text {
                                text: "STATUS"
                                font.family: root.fSans
                                font.pixelSize: root.tCaption
                                font.letterSpacing: 1.0
                                font.weight: Font.Medium
                                color: root.cMuted
                                Layout.preferredWidth: 132
                            }
                            Text {
                                text: "VERSION"
                                font.family: root.fSans
                                font.pixelSize: root.tCaption
                                font.letterSpacing: 1.0
                                font.weight: Font.Medium
                                color: root.cMuted
                                Layout.preferredWidth: 104
                                visible: root.width >= 980
                            }
                            Text {
                                text: "MIRRORS"
                                font.family: root.fSans
                                font.pixelSize: root.tCaption
                                font.letterSpacing: 1.0
                                font.weight: Font.Medium
                                color: root.cMuted
                                Layout.preferredWidth: 64
                                visible: root.width >= 860
                            }
                            Text {
                                text: "REGISTRARS"
                                font.family: root.fSans
                                font.pixelSize: root.tCaption
                                font.letterSpacing: 1.0
                                font.weight: Font.Medium
                                color: root.cMuted
                                Layout.preferredWidth: 80
                                visible: root.width >= 860
                            }
                            Text {
                                text: "SIZE"
                                font.family: root.fSans
                                font.pixelSize: root.tCaption
                                font.letterSpacing: 1.0
                                font.weight: Font.Medium
                                color: root.cMuted
                                horizontalAlignment: Text.AlignRight
                                Layout.preferredWidth: 72
                            }
                        }
                        Rectangle { Layout.fillWidth: true; height: 1; color: root.cHair }

                        ListView {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            ScrollBar.vertical: ConsoleScrollBar { }
                            model: ListModel { id: regionModel; objectName: "regionModel" }
                            delegate: Rectangle {
                                width: ListView.view.width
                                height: 52
                                color: rowMouse.containsMouse ? root.cSurfaceHi : "transparent"
                                Behavior on color { ColorAnimation { duration: root.motionFast; easing.type: Easing.OutCubic } }
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: root.sp4
                                    anchors.rightMargin: root.sp4
                                    spacing: root.sp3
                                    Rectangle {
                                        Layout.preferredWidth: 8
                                        Layout.preferredHeight: 8
                                        radius: 4
                                        color: model.registered ? root.cAccent
                                             : (model.error && model.error.length > 0
                                                ? root.cBad
                                                : Qt.rgba(0.961, 0.961, 0.941, 0.28))
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 1
                                        Text {
                                            Layout.fillWidth: true
                                            text: model.name && model.name.length ? model.name : model.path
                                            font.family: root.fSans
                                            font.pixelSize: root.tBody
                                            font.weight: Font.Medium
                                            color: root.cInk
                                            elide: Text.ElideRight
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: model.path
                                            font.family: root.fMono
                                            font.pixelSize: root.tCaption
                                            color: root.cFaint
                                            elide: Text.ElideRight
                                        }
                                    }
                                    Rectangle {
                                        Layout.preferredWidth: 132
                                        implicitHeight: 26
                                        radius: root.rPill
                                        color: model.registered ? Qt.rgba(1.0, 0.827, 0.157, 0.12)
                                             : (model.error && model.error.length > 0
                                                ? Qt.rgba(0.753, 0.396, 0.306, 0.14)
                                                : root.cPanel)
                                        border.width: 1
                                        border.color: model.registered ? Qt.rgba(1.0, 0.827, 0.157, 0.45)
                                                    : (model.error && model.error.length > 0
                                                       ? Qt.rgba(0.753, 0.396, 0.306, 0.45)
                                                       : root.cHairSoft)
                                        Text {
                                            anchors.centerIn: parent
                                            text: model.registered ? "Registered"
                                                : (model.error && model.error.length > 0
                                                   ? "Read failed" : "Not registered")
                                            font.family: root.fSans
                                            font.pixelSize: root.tCaption
                                            font.weight: Font.Medium
                                            color: model.registered ? root.cAccent
                                                 : (model.error && model.error.length > 0
                                                    ? root.cBadText : root.cMuted)
                                        }
                                    }
                                    Text {
                                        text: model.latest && model.latest.length ? model.latest : "-"
                                        font.family: root.fMono
                                        font.pixelSize: root.tCaption
                                        color: root.cTan
                                        elide: Text.ElideRight
                                        Layout.preferredWidth: 104
                                        visible: root.width >= 980
                                    }
                                    Text {
                                        text: model.mirrors >= 0 ? String(model.mirrors) : "-"
                                        font.family: root.fMono
                                        font.pixelSize: root.tSmall
                                        color: root.cMuted
                                        Layout.preferredWidth: 64
                                        visible: root.width >= 860
                                    }
                                    Text {
                                        text: model.registrars >= 0 ? String(model.registrars) : "-"
                                        font.family: root.fMono
                                        font.pixelSize: root.tSmall
                                        color: root.cMuted
                                        Layout.preferredWidth: 80
                                        visible: root.width >= 860
                                    }
                                    Text {
                                        text: model.bytes > 0 ? root.fmtBytes(model.bytes) : "-"
                                        font.family: root.fMono
                                        font.pixelSize: root.tSmall
                                        color: root.cMuted
                                        horizontalAlignment: Text.AlignRight
                                        Layout.preferredWidth: 72
                                    }
                                }
                                Rectangle {
                                    anchors.bottom: parent.bottom
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    height: 1
                                    color: root.cHairSoft
                                    visible: !ListView.view || index < ListView.view.count - 1
                                }
                                MouseArea {
                                    id: rowMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: root.call("lookup", { region: model.path })
                                    ToolTip.visible: containsMouse
                                    ToolTip.delay: 400
                                    ToolTip.text: (model.error && model.error.length > 0)
                                                  ? model.error
                                                  : "Click to print the full registry entry"
                                }
                            }
                        }
                    }
                }

                OutputBox {
                    id: outR
                    Layout.fillWidth: true
                    Layout.preferredHeight: 132
                }
            }

            // ============ CONSUMER ============
            Flickable {
                id: consFlick
                anchors.fill: parent
                visible: root.currentTab === 2
                clip: true
                contentWidth: width
                contentHeight: consCol.implicitHeight
                ScrollBar.vertical: ConsoleScrollBar { }

                ColumnLayout {
                    id: consCol
                    // kept clear of the overlay scrollbar
                    width: consFlick.width - 24
                    spacing: root.sp4

                    // Each section has its own single-select region picker:
                    // clicking a region in the popup sets that section's
                    // region and closes it; the pinned chip below the header
                    // shows region · size with × to clear.
                    Section {
                        id: secFetch
                        numeral: "01"
                        heading: "Restore"
                        Hint {
                            text: "Get a region's map file from the network: pick a region, the app reads its content ID and checksum from the on-chain registry, then downloads and verifies the file for you."
                        }

                        RegionChip {
                            visible: root.fetchRegion !== ""
                            label: root.fetchRegion
                                   + (root.regionSizes[root.fetchRegion] !== undefined
                                      ? "  \u00b7  " + root.fmtBytes(root.regionSizes[root.fetchRegion]) : "")
                            onRemoved: root.setFetchRegion("")
                        }
                        RowLayout {
                            spacing: 12
                            SButton {
                            id: fetchPickBtn
                                text: (root.fetchRegion === "")
                                      ? (root.sizesLoading ? "Select region  (sizes loading…)" : "Select region ▾")
                                      : (root.fetchRegion + " ▾")
                                tip: "Pick a region to restore. Choosing one looks it up on-chain and auto-fills the CID + checksum to fetch."
                                onClicked: fetchPicker.open()
                                RegionPickPopup {
                                    id: fetchPicker
                                anchorItem: fetchPickBtn
                                    singleSelect: true
                                    single: root.fetchRegion
                                    onPicked: function(path) { root.setFetchRegion(path) }
                                }
                            }
                            Item { Layout.fillWidth: true }
                        }

                        GridLayout {
                            columns: 2
                            Layout.fillWidth: true
                            columnSpacing: 16
                            rowSpacing: 12
                            FieldCell {
                                label: "CID"
                                info: "The content ID of the snapshot on Logos Storage. Auto-filled from the on-chain registry when you pick a region - it identifies the exact bytes to fetch."
                                caption: {
                                    switch (root.fetchFillState) {
                                        case "ok":            return "from registry ✓"
                                        case "pending":       return "reading the registry…"
                                        case "unregistered":  return "not on the registry yet - nothing to fetch"
                                        case "unreachable":   return "registry unreachable - enter manually"
                                        default:              return "auto-filled from the registry when you pick a region"
                                    }
                                }
                                captionColor: root.fetchFillState === "unreachable" ? root.cWarn
                                            : (root.fetchFillState === "ok" ? root.cTeal : root.cMuted)
                                MonoField {
                                    id: fCid
                                    objectName: "fCid"
                                    placeholderText: "from the registry"
                                    // A light presence check: non-empty is
                                    // enough for a CID.
                                    validation: fCid.text.trim().length > 0 ? "valid" : "none"
                                }
                            }
                            FieldCell {
                                label: "PUBLISHED MD5 (HEX)"
                                info: "The checksum recorded on-chain for this snapshot. The restore verifies the downloaded file against this - a mismatch means the data was tampered with or changed since registration."
                                caption: "the registered checksum - auto-filled"
                                MonoField {
                                    id: fMd5
                                    objectName: "fMd5"
                                    placeholderText: "from the registry"
                                    validation: {
                                        const t = fMd5.text.trim()
                                        if (t.length === 0) return "none"
                                        return /^[0-9a-fA-F]{32}$/.test(t) ? "valid" : "invalid"
                                    }
                                }
                            }
                        }
                        ProgressTrack {
                            visible: root.longJobBusy
                            fraction: -1
                            label: root.longJobBusy
                                   ? "Working in the background - progress is in the Tasks panel above."
                                   : ""
                        }
                        RowLayout {
                            spacing: 12
                            PButton {
                                enabled: root.fetchRegion !== "" && !root.longJobBusy
                                text: "Restore + import"
                                tip: "Downloads the snapshot from Logos Storage by its CID, verifies it against the on-chain checksum, and imports it to your local catalog. Runs in the background (large regions take minutes)."
                                onClicked: root.call("fetch", {
                                    region: root.fetchRegion,
                                    cid: fCid.text.trim(),
                                    md5_hex: fMd5.text.trim(),
                                    // Job mode: a fetch pulls the full region
                                    // PBF — minutes — so its result comes via
                                    // job_status polls, not this call.
                                    job: true
                                })
                            }
                            Item { Layout.fillWidth: true }
                        }
                    }

                    Section {
                        id: secImport
                        numeral: "02"
                        heading: "Import a local PBF"
                        Hint {
                            text: "Already have a .osm.pbf file on disk? Pick its region, point at the file, and import it into your local catalog. No network needed."
                        }

                        RegionChip {
                            visible: root.importRegion !== ""
                            label: root.importRegion
                                   + (root.regionSizes[root.importRegion] !== undefined
                                      ? "  \u00b7  " + root.fmtBytes(root.regionSizes[root.importRegion]) : "")
                            onRemoved: root.setImportRegion("")
                        }
                        RowLayout {
                            spacing: 12
                            SButton {
                            id: importPickBtn
                                text: (root.importRegion === "")
                                      ? (root.sizesLoading ? "Select region  (sizes loading…)" : "Select region ▾")
                                      : (root.importRegion + " ▾")
                                tip: "Pick which region your local PBF file is for - import matches it to the right catalog entry."
                                onClicked: importPicker.open()
                                RegionPickPopup {
                                    id: importPicker
                                anchorItem: importPickBtn
                                    singleSelect: true
                                    single: root.importRegion
                                    onPicked: function(path) { root.setImportRegion(path) }
                                }
                            }
                            Item { Layout.fillWidth: true }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            FieldCell {
                                label: "PBF FILE"
                                info: "A .osm.pbf file on your disk (downloaded any way you like). Import validates it and records it in your local catalog so the app treats it as a known region. No network needed."
                                caption: "a .osm.pbf file on disk"
                                MonoField { id: impPath; placeholderText: "/path/to/region-latest.osm.pbf" }
                            }
                        }
                        RowLayout {
                            spacing: 12
                            SButton {
                                // The region's hosted snapshot is already on
                                // disk in the cache dir — one click fills the
                                // path from the local catalog.
                                visible: root.cachedPathFor(root.importRegion) !== ""
                                text: "use cached file"
                                tip: "Fills the path from this region's file already in your cache dir, if you've hosted or restored it before."
                                onClicked: impPath.text = root.cachedPathFor(root.importRegion)
                            }
                            SButton {
                                enabled: root.importRegion !== "" && impPath.text.trim().length > 0
                                text: "Import (validate + catalog)"
                                tip: "Validates the local PBF file and records it in your local catalog. No network, no storage node, no chain - purely local bookkeeping."
                                onClicked: root.call("import", {
                                    region: root.importRegion,
                                    pbf: impPath.text.trim()
                                })
                            }
                            PButton {
                                // The full local-import workflow: verify the file
                                // against Geofabrik's published MD5, store in Logos
                                // Storage, and print the registration tx.
                                enabled: root.importRegion !== "" && impPath.text.trim().length > 0
                                text: "Verify + store + register tx"
                                tip: "Full workflow: verifies the file against Geofabrik's official published MD5, stores it on Logos Storage (gets a CID), and builds the registration transaction for your wallet to sign."
                                onClicked: root.call("import", {
                                    region: root.importRegion,
                                    pbf: impPath.text.trim(),
                                    store: true,
                                    registrar_hex: registrar.text.trim()
                                })
                            }
                            Item { Layout.fillWidth: true }
                        }
                    }

                    Section {
                        id: secUpdate
                        numeral: "03"
                        heading: "Update check"
                        Hint {
                            text: "Map data changes over time. Pick a region you hold and check whether Geofabrik has published a newer snapshot worth fetching."
                        }

                        RegionChip {
                            visible: root.updateRegion !== ""
                            label: root.updateRegion
                                   + (root.regionSizes[root.updateRegion] !== undefined
                                      ? "  \u00b7  " + root.fmtBytes(root.regionSizes[root.updateRegion]) : "")
                            onRemoved: root.setUpdateRegion("")
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            SButton {
                            id: updatePickBtn
                                text: (root.updateRegion === "")
                                      ? (root.sizesLoading ? "Select region  (sizes loading…)" : "Select region ▾")
                                      : (root.updateRegion + " ▾")
                                tip: "Pick one of your cataloged regions to check for a newer published snapshot."
                                onClicked: updatePicker.open()
                                RegionPickPopup {
                                    id: updatePicker
                                anchorItem: updatePickBtn
                                    singleSelect: true
                                    single: root.updateRegion
                                    onPicked: function(path) { root.setUpdateRegion(path) }
                                }
                            }
                            SButton {
                                Layout.alignment: Qt.AlignBottom
                                enabled: root.updateRegion !== ""
                                text: "Check for newer snapshot"
                                tip: "Compares your local version against Geofabrik's latest published snapshot for this region - tells you when it's time to re-fetch (and re-register) fresh data."
                                onClicked: root.call("update", {
                                    region: root.updateRegion
                                })
                            }
                            Item { Layout.fillWidth: true }
                        }
                        RowLayout {
                            spacing: 12
                            SButton {
                                text: "Local catalog"
                                tip: "Lists the regions this machine knows: everything you've hosted, restored, or imported, with each one's CID, MD5 and version."
                                onClicked: root.call("catalog")
                            }
                            Item { Layout.fillWidth: true }
                        }
                    }

                    OutputBox {
                        id: out2
                        Layout.fillWidth: true
                        Layout.preferredHeight: 260
                        Layout.bottomMargin: 8
                    }
                }
            }
            // ============ GUIDE ============
            // The bundled documentation: a doc list on the left, the rendered
            // page on the right. The markdown ships as string constants in
            // guide/GuideDocs.js (a pragma-library JS file inside the QML
            // dir, packaged with it) — the sandboxed engine can read files
            // from its own qml tree through the type loader, but QML
            // XMLHttpRequest is disabled for local files (Qt 6 default) and
            // the engine's network stack is deny-all in Basecamp, so runtime
            // file reads were not an option (see STATE.md).
            Item {
                anchors.fill: parent
                visible: root.currentTab === 4

                RowLayout {
                    anchors.fill: parent
                    spacing: 16

                    // -- Doc list --
                    Rectangle {
                        Layout.preferredWidth: 220
                        Layout.fillHeight: true
                        Layout.alignment: Qt.AlignTop
                        radius: root.rLg
                        color: root.cSurface
                        border.width: 1
                        border.color: root.cHairSoft
                        clip: true

                        ColumnLayout {
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 10
                            spacing: 8
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                Rectangle { width: 6; height: 6; radius: 3; color: root.cTeal }
                                Text {
                                    text: "GUIDE"
                                    font.family: root.fSans
                                    font.pixelSize: 11
                                    font.letterSpacing: 1.4
                                    font.weight: Font.Medium
                                    color: root.cMuted
                                }
                                Item { Layout.fillWidth: true }
                            }
                            ListView {
                                id: guideList
                                Layout.fillWidth: true
                                Layout.preferredHeight: contentItem.childrenRect.height
                                clip: true
                                spacing: 2
                                model: ListModel {
                                    id: guideModel
                                    Component.onCompleted: {
                                        // The doc list comes from the library,
                                        // so titles can't drift from the docs.
                                        if (typeof GuideDocs === "undefined") return
                                        for (const d of GuideDocs.list())
                                            append({ did: d.id, title: d.title })
                                    }
                                }
                                delegate: Rectangle {
                                    width: guideList.width
                                    height: 44
                                    radius: root.rMd
                                    color: root.guideDoc === model.did ? root.cPanelHi
                                         : (guideMouse.containsMouse ? Qt.rgba(0.886, 0.878, 0.788, 0.05) : "transparent")
                                    Behavior on color { ColorAnimation { duration: 150; easing.type: Easing.InOutQuad } }
                                    Rectangle {
                                        visible: root.guideDoc === model.did
                                        anchors.left: parent.left
                                        anchors.leftMargin: 6
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 3; height: 18; radius: 1
                                        color: root.cAccent
                                    }
                                    Text {
                                        anchors.verticalCenter: parent.verticalCenter
                                        anchors.left: parent.left
                                        anchors.leftMargin: 16
                                        anchors.right: parent.right
                                        anchors.rightMargin: 8
                                        text: model.title
                                        font.family: root.fSans
                                        font.pixelSize: 12
                                        font.weight: root.guideDoc === model.did ? Font.DemiBold : Font.Medium
                                        color: root.guideDoc === model.did ? root.cTan : root.cMuted
                                        elide: Text.ElideRight
                                    }
                                    MouseArea {
                                        id: guideMouse
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.guideDoc = model.did
                                    }
                                }
                            }
                            Item { Layout.fillHeight: true }
                        }
                    }

                    // -- The rendered page --
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: root.rLg
                        color: root.cSurface
                        border.width: 1
                        border.color: root.cHairSoft
                        clip: true

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 14
                            spacing: 10

                            // The active document's title.
                            Text {
                                Layout.fillWidth: true
                                text: (typeof GuideDocs !== "undefined" && GuideDocs.doc(root.guideDoc))
                                      ? GuideDocs.doc(root.guideDoc).title : ""
                                font.family: root.fSerif
                                font.pixelSize: 19
                                font.letterSpacing: -0.2
                                color: root.cInk
                                elide: Text.ElideRight
                            }

                            ScrollView {
                                id: guideScroll
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                ScrollBar.vertical: ConsoleScrollBar { }
                                Text {
                                    id: guideText
                                    objectName: "guideText"
                                    width: guideScroll.availableWidth
                                    text: (typeof GuideDocs !== "undefined" && GuideDocs.doc(root.guideDoc))
                                          ? GuideDocs.doc(root.guideDoc).body : ""
                                    textFormat: Text.MarkdownText
                                    wrapMode: Text.Wrap
                                    font.family: root.fSans
                                    font.pixelSize: 13
                                    lineHeight: 1.5
                                    lineHeightMode: Text.ProportionalHeight
                                    color: root.cInk
                                    onLinkActivated: function(link) { Qt.openUrlExternally(link) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // The wallet setup popup instance (component defined above).
    WalletPopup { id: walletPopup }
}
