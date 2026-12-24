import QtQuick

// App-themed replacement for WallezKit's Theme.qml, overwritten into
// the bundled kit at package time (see withWallezKit in flake.nix and
// app/flake.nix). The kit exposes no theme injection point and its
// default palette is a blue/charcoal theme disconnected from this
// app. Every property the kit reads is kept, mapped onto the app
// tokens in Main.qml: dark green canvas #152521, off-white ink
// #f5f5ef, yellow accent #ffd328, tan #e2e0c9, steel teal #5f797c.
QtObject {
    id: theme

    readonly property color bgCanvas: "#152521"
    readonly property color bgSurface: "#1b2f2a"
    readonly property color bgSurfaceElevated: "#1e332d"
    readonly property color bgSurfaceSubtle: "#243b34"
    readonly property color bgInsetTrough: "#0b1512"
    readonly property color bgGlassOverlay: Qt.rgba(0.04, 0.08, 0.07, 0.85)

    readonly property color borderSubtle: Qt.rgba(0.961, 0.961, 0.941, 0.14)
    readonly property color borderCard: Qt.rgba(0.961, 0.961, 0.941, 0.20)
    readonly property color borderActive: "#ffd328"

    // Primary button: the app yellow accent, dark text via textPrimary
    // staying off-white for modal headings means the kit ConnectButton
    // is not used; Main.qml renders its own PButton. These values keep
    // modal primary actions on-theme.
    readonly property color btnPrimaryTop: "#ffd328"
    readonly property color btnPrimaryBottom: "#e0bd20"
    readonly property color btnPrimaryHoverTop: "#ffdc52"
    readonly property color btnPrimaryHoverBottom: "#ffd328"
    readonly property color btnPrimaryPressed: "#e0bd20"
    readonly property color btnPrimaryBorderSides: Qt.rgba(0, 0, 0, 0.18)
    readonly property color btnPrimaryShadow: Qt.rgba(1.0, 0.827, 0.157, 0.30)

    // Secondary button: steel teal outline on canvas, as SButton.
    readonly property color btnSecondaryTop: "transparent"
    readonly property color btnSecondaryBottom: "transparent"
    readonly property color btnSecondaryHoverTop: Qt.rgba(0.373, 0.475, 0.486, 0.18)
    readonly property color btnSecondaryHoverBottom: Qt.rgba(0.373, 0.475, 0.486, 0.18)
    readonly property color btnSecondaryPressed: Qt.rgba(0.373, 0.475, 0.486, 0.28)
    readonly property color btnSecondaryBorderSides: Qt.rgba(0.373, 0.475, 0.486, 0.85)
    readonly property color btnSecondaryShadow: Qt.rgba(0, 0, 0, 0.35)

    readonly property color accentOrange: "#c9a23f"
    readonly property color accentCyan: "#c6ebf7"
    readonly property color accentYellow: "#ffd328"
    readonly property color statusSuccess: "#8fb573"
    readonly property color statusWarning: "#c9a23f"
    readonly property color statusDanger: "#c0654e"
    readonly property color statusError: "#c0654e"
    readonly property color statusShielded: "#a18863"
    readonly property color statusPublic: "#5f797c"

    readonly property color textPrimary: "#f5f5ef"
    readonly property color textSecondary: Qt.rgba(0.961, 0.961, 0.941, 0.70)
    readonly property color textMuted: Qt.rgba(0.961, 0.961, 0.941, 0.55)
    readonly property color textDisabled: Qt.rgba(0.961, 0.961, 0.941, 0.34)

    readonly property string fontFamily: "Public Sans, DejaVu Sans, sans-serif"
    readonly property string fontMono: "Fira Mono, DejaVu Sans Mono, monospace"

    readonly property int titleText: 30
    readonly property int panelTitleText: 24
    readonly property int subtitleText: 16
    readonly property int primaryText: 14
    readonly property int secondaryText: 12
    readonly property int badgeText: 10

    readonly property int fontSizeDisplay: 42
    readonly property int fontSizeHero: 32
    readonly property int fontSizeTitle: panelTitleText
    readonly property int fontSizeSubtitle: subtitleText
    readonly property int fontSizeBody: primaryText
    readonly property int fontSizeSmall: secondaryText
    readonly property int fontSizeTiny: badgeText

    readonly property int weightRegular: 400
    readonly property int weightMedium: 500
    readonly property int weightBold: 700

    readonly property int spacingTiny: 4
    readonly property int spacingSmall: 8
    readonly property int spacingMedium: 12
    readonly property int spacingLarge: 16
    readonly property int spacingXlarge: 20
    readonly property int spacingXxlarge: 40

    readonly property int radiusTiny: 2
    readonly property int radiusSmall: 4
    readonly property int radiusMedium: 6
    readonly property int radiusLarge: 8
    readonly property int radiusPill: 999
    readonly property int radiusButton: 6
    readonly property int radiusCard: 8
    readonly property int radiusInset: 6
}
