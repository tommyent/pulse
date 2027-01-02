// Run from the project: SPARKLE=.build/artifacts/sparkle/Sparkle/Sparkle.xcframework/macos-arm64_x86_64; swiftc -F "$SPARKLE" -Xlinker -rpath -Xlinker "$SPARKLE" Sources/PulseCore/*.swift $(find Sources/Pulse -name "*.swift" ! -name PulseApp.swift) Checks/SettingsStateChecks.swift Checks/ThemeChecks.swift -o /tmp/pulse-state-check && /tmp/pulse-state-check
// Builds every source but the app's entry point, so it stands in for the two things PulseApp.swift defines.
import ServiceManagement
import SwiftUI

// the sources' Resources, as the app's bundle holds them (the built-in themes' files)
extension Bundle { static let pulseResources = Bundle(path: URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appending(path: "Sources/Pulse").path)! }
final class OverlayHostingView<Content: View>: NSHostingView<Content> {}

@main
enum SettingsStateChecks {
    @MainActor static func main() {
        // What this build is, for About Pulse and the foot of Settings: a release shows its version and build, any other
        // build its commit too (package.sh writes PulseCommit for those), and a bundle without Info.plist says so.
        let release: [String: Any] = ["CFBundleShortVersionString": "0.5.0", "CFBundleVersion": "10"]
        assert(AboutPulse.line(release) == "Pulse 0.5.0 (10)", AboutPulse.line(release))
        assert(AboutPulse.build(release) == "10", "the About panel's version is the build alone for a release")
        let test = release.merging(["PulseCommit": "3d439a4"]) { $1 }
        assert(AboutPulse.line(test) == "Pulse 0.5.0 (10, 3d439a4)", AboutPulse.line(test))
        assert(AboutPulse.build(test) == "10, 3d439a4", "a test build's About panel shows its commit")
        assert(AboutPulse.line([:]) == "Pulse (development build)", AboutPulse.line([:]))
        let macOS = OperatingSystemVersion(majorVersion: 26, minorVersion: 7, patchVersion: 3)
        assert(AboutPulse.line(release, includeBuild: false) == "Pulse 0.5.0")
        assert(AboutPulse.bugReport(release, macOS: macOS) == "Pulse 0.5.0 (10), macOS 26.7.3")
        assert(AboutPulse.bugReport(test, macOS: macOS) == "Pulse 0.5.0 (10, 3d439a4), macOS 26.7.3")
        if CommandLine.arguments.contains("--version-only") {
            print("Version checks passed: Settings line, About, and version copied for a bug report")
            return
        }
        if CommandLine.arguments.contains(where: { $0.hasPrefix("--theme-files") }) {
            ThemeChecks.checkSharedFiles(record: CommandLine.arguments.contains("--theme-files-record"))
            return
        }
        if CommandLine.arguments.contains("--break-only") {
            checkBreakPet()
            checkBreakOverlayEscape()
            print("Break pet and overlay Escape checks passed")
            return
        }

        // a state.json written before breaks existed: every value it holds survives, and breaks get their defaults
        let legacy = Data("""
        {"enabled":["claude","codex","grok"],"order":["codex","claude","grok","antigravity"],"alwaysOnTop":false,
         "showOverlay":true,"lightMode":true,"glassTint":false,"dock":"bottom","showPet":false,"showRemaining":true,
         "voiceHotKey":{"keyCode":49,"carbonModifiers":6144,"label":"⌥⇧Space"},
         "limitAlerts":{"claude.session_5h":782000000},
         "batterySettings":{"showInRail":false,"alerts":true,"lowPercent":30,"criticalPercent":15,"lowSound":"Glass",
                            "lowLoops":false,"criticalSound":null,"criticalLoops":true,"pushover":false}}
        """.utf8)
        let p = try! JSONDecoder().decode(AppState.Persisted.self, from: legacy)
        assert(p.enabled == [.claude, .codex, .grok] && p.order == [.codex, .claude, .grok, .antigravity])
        assert(!p.alwaysOnTop && p.showOverlay && p.appearance == .glass && p.dock == .bottom)
        assert(p.showPet == false && p.showRemaining == true && p.voiceHotKey?.label == "⌥⇧Space")
        assert(p.limitAlerts?["claude.session_5h"] == Date(timeIntervalSinceReferenceDate: 782000000))
        assert(p.battery.lowPercent == 30 && p.battery.criticalPercent == 15 && !p.battery.showInRail && p.battery.criticalSound == nil)
        assert(p.breakSettings == nil && p.breaks == BreakSettings())
        assert(p.agentSettings == nil && p.agents == AgentSettings() && !p.agents.showOnRail, "a state from before the agents ring leaves it off")
        assert(p.hiddenPools == nil, "a state from before pool switches shows every pool")
        assert(p.agyHold == nil, "a state from before the Antigravity hold holds nothing back")
        var held = AppState.Persisted()
        held.agyHold = AgyPause.Hold(network: true, spent: 2)
        let heldBack = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(held))
        assert(heldBack.agyHold == AgyPause.Hold(network: true, spent: 2), "the Antigravity hold survives a save and a load")
        var switched = AppState.Persisted()
        switched.hiddenPools = ["antigravity.Claude and GPT"]
        let reread = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(switched))
        assert(reread.hiddenPools == ["antigravity.Claude and GPT"], "a switched-off pool stays off after a relaunch")
        // The finish and wallpapers survive a save. An unknown finish costs only itself.
        var levelled = AppState.Persisted()
        levelled.breaks.collection = .v2
        levelled.glassLevel = .frosted; levelled.wallpaperLight = "light-1a2b3c4d.jpg"; levelled.wallpaperDark = "pulse"
        levelled.railFocusLight = CGPoint(x: 0.1, y: 0.4)
        levelled.railFocusDark = CGPoint(x: 0.8, y: 0.6)
        levelled.setRailCrop(WallpaperCrop(focus: levelled.railFocusDark!, zoom: 2, rotated: true), light: false)
        let levelledBack = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(levelled))
        assert(levelledBack.breaks.collection == .v2 && !levelledBack.breaks.enabled)
        assert(levelledBack.glassLevel == .frosted && levelledBack.wallpaperLight == "light-1a2b3c4d.jpg" && levelledBack.wallpaperDark == "pulse")
        let classicGlass = ThemeStore.shared.themes.first { $0.id == "classic-glass" }!
        let classicSolid = ThemeStore.shared.themes.first { $0.id == "classic-solid" }!
        assert(levelledBack.glass(for: classicGlass, slot: .light)?.wallpaper == levelled.wallpaperLight)
        assert(levelledBack.glass(for: classicGlass, slot: .dark)?.wallpaper == levelled.wallpaperDark)
        assert(levelledBack.glass(for: classicGlass, slot: .light)?.wallpaperCrop.focus == levelled.railFocusLight)
        assert(levelledBack.glass(for: classicGlass, slot: .dark)?.wallpaperCrop.focus == levelled.railFocusDark)
        levelled.wallpaperDark = "replacement.jpg"
        assert(levelled.railRotatedDark == nil && levelled.railZoomDark == nil && levelled.railFocusDark == nil && levelled.railFocusLight == levelledBack.railFocusLight)
        let wide = CGSize(width: 400, height: 100), tall = CGSize(width: 20, height: 100)
        assert(WallpaperCrop().rect(image: wide, panel: tall) == CGRect(x: 190, y: 0, width: 20, height: 100))
        assert(WallpaperCrop(focus: .zero).rect(image: wide, panel: tall) == CGRect(x: 0, y: 0, width: 20, height: 100))
        assert(WallpaperCrop(focus: CGPoint(x: 1, y: 1)).rect(image: tall, panel: wide) == CGRect(x: 0, y: 95, width: 20, height: 5))
        assert(levelledBack.glass(for: classicGlass, slot: .light)?.wallpaperCrop.zoom == 1)
        assert(levelledBack.glass(for: classicGlass, slot: .dark)?.wallpaperCrop.zoom == 2)
        assert(levelledBack.glass(for: classicGlass, slot: .dark)?.wallpaperCrop.rotated == true)
        assert(levelledBack.glass(for: classicGlass, slot: .light)?.wallpaperCrop.rotated == false)
        let quarterTurn = WallpaperCrop(focus: .zero, zoom: 2, rotated: true)
        assert(quarterTurn.rect(image: tall, panel: wide) == CGRect(x: 0, y: 0, width: 10, height: 40))
        assert(quarterTurn.rect(image: wide, panel: tall) == CGRect(x: 0, y: 0, width: 200, height: 40))
        checkWallpaperRendering()
        let upperLeft = WallpaperCrop(focus: .zero, zoom: 2).rect(image: tall, panel: wide)
        let lowerRight = WallpaperCrop(focus: CGPoint(x: 1, y: 1), zoom: 2).rect(image: tall, panel: wide)
        assert(upperLeft == CGRect(x: 0, y: 0, width: 10, height: 2.5))
        assert(lowerRight == CGRect(x: 10, y: 97.5, width: 10, height: 2.5))
        assert(WallpaperCrop(zoom: 0).zoom == 1 && WallpaperCrop(zoom: 100).zoom == 4)
        // Reusing the same image and size must still sample the new part of the picture.
        let split = CGContext(data: nil, width: 200, height: 40, bitsPerComponent: 8, bytesPerRow: 800,
                              space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        split.setFillColor(CGColor(gray: 0, alpha: 1))
        split.fill(CGRect(x: 0, y: 0, width: 200, height: 40))
        split.setFillColor(CGColor(gray: 1, alpha: 1))
        split.fill(CGRect(x: 100, y: 0, width: 100, height: 40))
        let picture = (image: split.makeImage()!, key: "split-wallpaper-check")
        assert(WallpaperReader.read(picture, size: tall, crop: WallpaperCrop(focus: .zero))?.light == true)
        assert(WallpaperReader.read(picture, size: tall, crop: WallpaperCrop(focus: CGPoint(x: 1, y: 0)))?.light == false)
        let focus = CGPoint(x: 0.23, y: 0.5)
        let mixed = WallpaperReader.read(picture, size: wide, crop: WallpaperCrop(focus: focus))!
        let black = WallpaperReader.read(picture, size: wide, crop: WallpaperCrop(focus: focus, zoom: 4))!
        assert(mixed.wash > 0 && black.light && black.wash == 0)
        assert(levelledBack.glass(for: classicSolid, slot: .light) == nil)

        assert(try! JSONDecoder().decode(AppState.Persisted.self, from: Data(#"{"glassLevel":"shiny","showPet":false}"#.utf8)).glassLevel == nil)
        // the words on a wallpaper: dark on white, light on black, and a wash only when neither reaches 4.5:1
        let onWhite = WallpaperReading.choose(dark: 1, bright: 1), onBlack = WallpaperReading.choose(dark: 0, bright: 0)
        assert(!onWhite.light && onWhite.wash == 0 && onWhite.contrast > 15 && onBlack.light && onBlack.wash == 0 && onBlack.contrast > 15)
        let busy = WallpaperReading.choose(dark: 0.02, bright: 0.6)   // dark shadows and bright highlights in one panel
        assert(busy.wash > 0 && busy.contrast >= WallpaperReading.target, "a busy picture gets a wash up to 4.5:1: \(busy)")
        assert(Wallpaper.isApples(URL(fileURLWithPath: "/System/Library/CoreServices/DefaultDesktop.heic"))
               && !Wallpaper.isApples(URL(fileURLWithPath: "/Users/someone/Downloads/photo.jpeg")))
        assert(Wallpaper.isFileName("dark-1a2b3c4d.jpeg") && !Wallpaper.isFileName("../state.json") && !Wallpaper.isFileName(".hidden.jpg"))
        assert(Bundle.pulseResources.url(forResource: "Resources/wallpapers/default-dark", withExtension: "jpg") != nil
               && Bundle.pulseResources.url(forResource: "Resources/wallpapers/default-light", withExtension: "jpg") != nil, "Pulse's own two pictures ship")
        for holiday in BreakHoliday.all {
            let base = "Resources/\(holiday.video)"
            assert(Bundle.pulseResources.url(forResource: base, withExtension: "mp4") != nil, "Missing \(holiday.name) film")
            let poster = Bundle.pulseResources.url(forResource: base + "-poster", withExtension: "jpg")
            assert(poster.flatMap(NSImage.init(contentsOf:))?.isValid == true, "Missing or unreadable \(holiday.name) still")
        }

        // Saving migrates Tint to Appearance, drops obsolete appearance keys, and preserves unrelated settings.
        let again = try! JSONSerialization.jsonObject(with: JSONEncoder().encode(p)) as! [String: Any]
        let before = try! JSONSerialization.jsonObject(with: legacy) as! [String: Any]
        for key in before.keys where key != "lightMode" && key != "glassTint" { assert(again[key] != nil, "lost \(key)") }
        assert(again["appearance"] as? String == "glass" && again["glassTint"] == nil && again["lightMode"] == nil)
        for obsolete in ["true", "false", "null", "\"obsolete\""] {
            let data = Data("{\"enabled\":[],\"order\":[],\"alwaysOnTop\":true,\"showOverlay\":true,\"lightMode\":\(obsolete)}".utf8)
            let decoded = try! JSONDecoder().decode(AppState.Persisted.self, from: data)
            let encoded = try! JSONSerialization.jsonObject(with: JSONEncoder().encode(decoded)) as! [String: Any]
            assert(encoded["lightMode"] == nil && decoded.showOverlay, "unknown legacy values never affect current settings")
        }
        for (old, expected) in [("true", PulseAppearance.solid), ("false", .glass), ("null", .solid), ("\"obsolete\"", .solid)] {
            let data = Data("{\"enabled\":[],\"order\":[],\"alwaysOnTop\":true,\"showOverlay\":true,\"glassTint\":\(old)}".utf8)
            let migrated = try! JSONDecoder().decode(AppState.Persisted.self, from: data)
            assert(migrated.appearance == expected)
            let encoded = try! JSONSerialization.jsonObject(with: JSONEncoder().encode(migrated)) as! [String: Any]
            assert(encoded["glassTint"] == nil && encoded["appearance"] as? String == expected.rawValue)
            for look in [PulseAppearance.glass, .solid] {
                var object = try! JSONSerialization.jsonObject(with: data) as! [String: Any]
                object["appearance"] = look.rawValue
                let explicit = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONSerialization.data(withJSONObject: object))
                assert(explicit.appearance == look, "the current selection takes precedence over the old Tint key")
            }
        }
        assert(again["breakSettings"] == nil)
        var changed = p
        changed.breaks.enabled = true
        changed.breaks.ownIdeas = "Hum a tune"
        changed.tucked = true
        changed.tuckPeek = true
        changed.railView = .needsYou
        changed.agents.showOnRail = true
        changed.agents.waitMinutes = 10
        let back = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(changed))
        assert(back.breaks.enabled && back.breaks.ownIdeas == "Hum a tune" && back.battery == p.battery && back.dock == .bottom)
        assert(back.tucked == true && back.tuckPeek == true, "a tucked rail stays tucked across launches")
        assert(p.railView == nil && back.railView == .needsYou, "a state from before the rail's views grows on hover; a chosen one stays")
        let rail = AppState(flavor: .inert)
        rail.persisted.railView = .needsYou
        rail.railItems = ["agents"]
        let overlay = OverlayView(state: rail)
        assert(overlay.shownItems(voiceOn: false) == ["agents"])
        assert(overlay.shownItems(voiceOn: true) == ["agents", "pet"], "a live call is never hidden")
        rail.hoveringOverlay = true
        assert(overlay.shownItems(voiceOn: false) == nil, "the pointer on the rail brings out every ring")
        rail.hoveringOverlay = false
        assert(overlay.shownItems(voiceOn: false) == ["agents"], "and off it, only what needs you is left")
        rail.toggleSide("agents")
        assert(overlay.shownItems(voiceOn: false) == nil, "an open card keeps them")
        assert(back.agents.showOnRail && back.agents.waitMinutes == 10 && back.agents.holdDuringCalls, "the agents ring stays on across launches")
        let newerAgents = try! JSONDecoder().decode(AppState.Persisted.self, from: Data(#"{"enabled":["claude"],"agentSettings":{"showOnRail":true,"waitMinutes":"soon","sound":"Glass"}}"#.utf8))
        assert(newerAgents.agents.showOnRail && newerAgents.agents.sound == "Glass" && newerAgents.agents.waitMinutes == 5, "one unreadable agents value costs only itself")

        // the agents card's shortcut: the default (⌥⌘K) unless changed, and held only while the agents ring is on the rail.
        // A saved state holds no value for the default, so it follows the default when that changes
        assert(p.agentsHotKey == nil && back.agentsHotKey == nil, "a state from before the shortcut has the default")
        assert(back.agentsShortcut(rexFound: true).combo == .agentsDefault && back.agentsShortcut(rexFound: true).note == nil)
        assert(back.agentsShortcut(rexFound: false).combo == nil && back.agentsShortcut(rexFound: false).note == nil, "without Rex there is no ring, and no shortcut is held")
        assert(p.agentsShortcut(rexFound: true).combo == nil, "nor with the ring switched off")
        var hidden = back
        hidden.showOverlay = false
        assert(hidden.agentsShortcut(rexFound: true).combo == nil, "nor with the rings hidden")
        var keyed = back
        keyed.agentsHotKey = HotKeyCombo(keyCode: 11, carbonModifiers: 4352, label: "⌃⌘B")
        let rekeyed = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(keyed))
        assert(rekeyed.agentsShortcut(rexFound: true).combo?.label == "⌃⌘B", "a changed shortcut stays across launches")
        keyed.agentsHotKey = HotKeyCombo.none
        let cleared = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(keyed))
        assert(cleared.agentsHotKey == HotKeyCombo.none && cleared.agentsShortcut(rexFound: true).combo == nil && cleared.agentsShortcut(rexFound: true).note == nil,
               "a cleared shortcut stays cleared: it isn't the default again")
        // the voice shortcut's own combination is never taken from it: Settings says so instead
        keyed.agentsHotKey = keyed.voiceHotKey   // this state's saved voice shortcut, ⌥⇧Space
        keyed.showPet = true
        assert(keyed.agentsShortcut(rexFound: true).combo == nil && keyed.agentsShortcut(rexFound: true).note?.contains("⌥⇧Space") == true)
        keyed.voiceHotKey = nil   // the voice shortcut back at its default, ⌃⌥Space
        assert(keyed.agentsShortcut(rexFound: true).combo?.label == "⌥⇧Space", "free once the voice shortcut is another one")
        keyed.agentsHotKey = HotKeyCombo.voiceDefault
        assert(keyed.agentsShortcut(rexFound: true).combo == nil && keyed.agentsShortcut(rexFound: true).note?.contains("⌃⌥Space") == true)
        keyed.showPet = false
        assert(keyed.agentsShortcut(rexFound: true).combo == .voiceDefault, "or once the pet, and its shortcut with it, is hidden")

        // the oldest form: only the keys Pulse has always written
        let oldest = try! JSONDecoder().decode(AppState.Persisted.self, from: Data(#"{"enabled":["claude"],"order":["claude"],"alwaysOnTop":true,"showOverlay":true}"#.utf8))
        assert(oldest.battery == BatterySettings() && oldest.breaks == BreakSettings() && oldest.dock == nil && oldest.appearance == .solid
               && oldest.tucked == nil && oldest.tuckPeek == nil)
        checkUnreadableValues()
        checkTrackRendering()
        checkSkins()
        ThemeChecks.run()
        checkSettingsPanes()
        checkBreakPet()
        checkBreakOverlayEscape()
        checkAgentTitle()
        checkAgentsCard()
        checkArrivalPulse()
        print("Settings state checks passed: saved values preserved, Tint migrated, unreadable values cost only themselves and are kept in a copy, plain track grey without keylines in both looks, the agents card by Mac with its keyboard row in view, ring arrival pulses clear and never glow while empty")
    }

    @MainActor private static func checkBreakPet() {
        let layer = BreakAgentsLayer(rex: RexAgents(flavor: .preview), size: CGSize(width: 1440, height: 900),
                                     start: .now, petOnRight: true, still: true)
        assert(layer.actors([]).map(\.kind) == [.pet], "Show agents includes the large pet even without Rex")
        let cast = layer.actors([BreakAgent(id: "worker", app: .codex, blocked: false)])
        assert(cast.map(\.kind) == [.pet, .codex] && cast[0].width > cast[1].width)
    }

    /// Pressing Escape on the break screen must not trigger a shortcut or fall through to `noResponder` (alert beep).
    @MainActor private static func checkBreakOverlayEscape() {
        final class SpyBreakPanel: BreakPanel {
            var unhandledSelectors: [Selector] = []
            override func noResponder(for eventSelector: Selector) {
                unhandledSelectors.append(eventSelector)   // recorded without calling super, so the check stays silent
            }
        }
        let controller = BreakController()
        let host = NSHostingView(rootView: BreakOverlayView(controller: controller, size: CGSize(width: 800, height: 600)))
        host.frame = NSRect(x: 0, y: 0, width: 800, height: 600)
        let panel = SpyBreakPanel(contentRect: NSRect(x: -30000, y: -30000, width: 800, height: 600),
                                  styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.contentView = host
        panel.orderFront(nil)
        for _ in 0 ..< 6 {
            RunLoop.main.run(until: Date().addingTimeInterval(0.03))
            host.layoutSubtreeIfNeeded()
        }
        assert(panel.canBecomeKey, "BreakPanel takes keyboard focus while covering the screen")
        let esc = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                   windowNumber: panel.windowNumber, context: nil,
                                   characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
                                   isARepeat: false, keyCode: 53)!
        assert(!panel.performKeyEquivalent(with: esc), "Escape must not trigger a shortcut on the break screen")
        panel.sendEvent(esc)
        assert(panel.unhandledSelectors.isEmpty, "Escape must be swallowed by BreakPanel instead of reaching noResponder: \(panel.unhandledSelectors)")
        let letter = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                      windowNumber: panel.windowNumber, context: nil,
                                      characters: "a", charactersIgnoringModifiers: "a",
                                      isARepeat: false, keyCode: 0)!
        panel.sendEvent(letter)
        assert(panel.unhandledSelectors == [#selector(NSResponder.keyDown(with:))],
               "Non-Escape keys must still pass to super.keyDown: \(panel.unhandledSelectors)")
        panel.close()
    }

    /// The agents card as the app hosts it, with agents on two Macs and the other Mac's waiter far below the first 400
    /// points: each Mac under its heading, in order; the shortcut opens the card scrolled to that waiter; ↓ keeps the
    /// next row in view, and Return shows it. Read through the card's accessibility tree, as VoiceOver would.
    /// A row has about 133 points for the name, the folder and the Mac. Whichever is too long for that, the others still
    /// show.
    @MainActor private static func checkAgentTitle() {
        func drawn(_ name: String, _ folder: String, on host: String = "", width: CGFloat = 133) -> Data {
            var a = BreakAgent(id: "a", app: .claude, blocked: false)
            a.label = name
            a.folder = folder
            a.host = host
            let renderer = ImageRenderer(content: AgentTitle(row: .init(agent: a, state: .working))
                .frame(width: width, alignment: .leading).background(Color.white))
            renderer.scale = 2
            return NSBitmapImageRep(cgImage: renderer.cgImage!).representation(using: .png, properties: [:])!
        }
        let long = "Fix search results after switching tabs", deep = "search-results-after-switching-tabs"
        assert(drawn(long, "") == drawn(long, ""), "the same title is drawn the same")
        assert(drawn(long, "garden") != drawn(long, ""), "a long name leaves its folder in sight")
        assert(drawn(long, "garden") != drawn(long, "orchard"), "and says which folder it is")
        assert(drawn(long, "garden", on: "studio") != drawn(long, "garden", on: "cellar"), "and which Mac")
        assert(drawn(long, "garden", on: "studio") != drawn(long, "orchard", on: "studio"), "with the folder still there")
        assert(drawn(long, deep) != drawn("Water the plants before the weekend", deep), "a long folder leaves the name in sight")
        assert(drawn("Search", "garden", on: "studio-macbook") != drawn("Upload", "garden", on: "studio-macbook"), "so does a long Mac")
        assert(drawn("Search", "garden", on: "studio-macbook") != drawn("Search", "orchard", on: "studio-macbook"), "and the folder too")
        let narrow = drawn(long, deep, on: "studio-macbook", width: 100)
        assert(narrow != drawn(long, deep, on: "cellar-macbook", width: 100), "a long wait still leaves room for the Mac after ‘on’")
        assert(narrow != drawn("Water the plants before the weekend", deep, on: "studio-macbook", width: 100))
        assert(narrow != drawn(long, "watering-the-plants", on: "studio-macbook", width: 100))
    }

    @MainActor private static func checkAgentsCard() {
        guard AXIsProcessTrusted() else {
            // SwiftUI builds the tree only once an accessibility client asks, and asking needs the permission
            return print("Agents card hosted check SKIPPED: this terminal has no Accessibility permission")
        }
        NSApplication.shared.setActivationPolicy(.prohibited)   // no Dock icon, never active
        NSApplication.shared.finishLaunching()                  // without it, nothing answers the accessibility request
        func agent(_ id: String, host: String = "", waits minutes: Double? = nil) -> BreakAgent {
            var a = BreakAgent(id: id, app: .claude, blocked: minutes != nil, since: minutes.map { Date(timeIntervalSinceNow: -$0 * 60) })
            a.label = id
            a.host = host
            return a
        }
        let agents = (1 ... 20).map { agent(String(format: "here-%02d", $0)) }
            + [agent("studio-waits", host: "studio", waits: 9), agent("studio-works", host: "studio")]
        final class Box: ObservableObject {
            @Published var selection = AgentCardSelection()
            @Published var agents: [BreakAgent] = []
        }
        struct Card: View {
            @ObservedObject var box: Box
            var body: some View { AgentsCard(agents: box.agents, selection: box.selection, show: { _ in }, clear: { _ in }) }
        }
        let box = Box()
        box.agents = agents
        let host = NSHostingView(rootView: Card(box: box))
        host.frame = NSRect(x: 0, y: 0, width: 360, height: 560)
        let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        // asked from another thread: from this one, the request would wait on this very run loop
        let pid = getpid()
        Thread.detachNewThread {
            _ = AXUIElementSetAttributeValue(AXUIElementCreateApplication(pid), "AXManualAccessibility" as CFString, kCFBooleanTrue)
        }
        func spin() { for _ in 0 ..< 20 { RunLoop.main.run(until: Date().addingTimeInterval(0.05)); host.layoutSubtreeIfNeeded() } }
        // SwiftUI's nodes answer the NSAccessibility calls without the Swift conformance
        func children(_ e: Any) -> [AnyObject] { ((e as AnyObject).accessibilityChildren?() ?? nil)?.map { $0 as AnyObject } ?? [] }
        func role(_ e: AnyObject) -> NSAccessibility.Role? { e.accessibilityRole?() ?? nil }
        let heading = NSAccessibility.Role(rawValue: "AXHeading")
        func label(_ e: AnyObject) -> String { (e.accessibilityLabel?() ?? nil) ?? "" }
        func scrollViews(_ v: NSView) -> [NSScrollView] { (v as? NSScrollView).map { [$0] } ?? v.subviews.flatMap(scrollViews) }
        /// The selected row's label, and whether all of it is inside the scrolled view. A window that's never shown
        /// gives rows their places relative to each other; the scroll view says which part of them is in view.
        func selected() -> (label: String, inView: Bool) {
            guard let area = children(host).first(where: { role($0) == .scrollArea }), let scroll = scrollViews(host).first,
                  let row = children(area).first(where: { ($0.isAccessibilitySelected?() as Bool?) == true }) else { return ("", false) }
            let top = children(area).first?.accessibilityFrame?().maxY ?? 0   // the first heading, at the document's top
            let frame = row.accessibilityFrame?() ?? .zero, visible = scroll.documentVisibleRect
            // 6 points of slack: the rows' highlight padding reaches past the content's edges
            return (label(row), top - frame.maxY >= visible.minY - 6 && top - frame.minY <= visible.maxY + 6)
        }
        spin()
        guard let area = children(host).first(where: { role($0) == .scrollArea }) else { fatalError("the card's 22 rows should scroll") }
        let items = children(area).filter { role($0) == heading || role($0) == .button }
        let headings = items.filter { role($0) == heading }.map(label)
        assert(headings.count == 2 && headings[0].hasPrefix("This Mac")
               && headings[0].hasSuffix("· 20 working") && headings[1].hasPrefix("studio") && headings[1].hasSuffix("· 1 needs you · 1 working"),
               "each Mac's heading, this Mac first: \(headings)")
        let order = items.map { role($0) == heading ? "#" : String(label($0).prefix { $0 != "," && $0 != " " }) }
        assert(order == ["#"] + (1 ... 20).map { String(format: "here-%02d", $0) } + ["#", "studio-waits", "studio-works"], "the card's order: \(order)")

        let board = AgentBoard(agents, now: .now)
        let opened = selected()
        assert(opened.label.hasPrefix("studio-waits") && opened.inView, "the shortcut opens the card on the other Mac's waiter, scrolled into view: \(opened)")
        assert(box.selection.press(.down, in: board) == .select)
        spin()
        let down = selected()
        assert(down.label.hasPrefix("studio-works") && down.inView, "↓ moves to the next row and keeps it in view: \(down)")
        assert(box.selection.press(.enter, in: board) == .show(board.rows.first { $0.id == "studio-works" }!.agent), "Return shows that row's pane")

        // the selected row moves down the card when its agent goes idle, and the view goes with it
        for _ in 0 ..< 21 { _ = box.selection.press(.up, in: board) }
        spin()
        let top = selected()
        assert(top.label.hasPrefix("here-01") && top.inView, "↑ to the card's first row: \(top)")
        var resting = BreakAgent(id: "here-01", app: .claude, blocked: false, idle: true, since: .now)
        resting.label = "here-01"
        box.agents[0] = resting
        spin()
        let moved = selected()
        assert(moved.label.hasPrefix("here-01") && moved.inView, "the same row, now under Idle at the foot of this Mac's rows, in view: \(moved)")
        window.close()
    }

    @MainActor private static func checkUnreadableValues() {
        // What a newer Pulse might write: every value this one can read survives each one it can't.
        let newer = try! JSONDecoder().decode(AppState.Persisted.self, from: Data("""
        {"enabled":["grok","some-new-provider"],"order":["grok","some-new-provider","claude"],"alwaysOnTop":false,"showOverlay":true,
         "dock":"some-new-edge","railView":"some-new-view","showPet":false,"voiceHotKey":{"keyCode":"not a number"},"limitAlerts":"not a dictionary",
         "batterySettings":{"lowPercent":30},"unknownKey":1,
         "breakSettings":{"enabled":true,"ownIdeas":"Hum a tune","color":17,"microEvery":"soon","microLength":30}}
        """.utf8))
        assert(newer.enabled == [.grok] && newer.order == [.grok, .claude], "only the unknown accounts go")
        assert(!newer.alwaysOnTop && newer.showPet == false, "the rest of the file survives")
        assert(newer.dock == nil && newer.railView == nil && newer.voiceHotKey == nil && newer.limitAlerts == nil && newer.batterySettings == nil)
        assert(newer.breaks.enabled && newer.breaks.ownIdeas == "Hum a tune" && newer.breaks.microLength == 30,
               "own ideas survive a bad value beside them")
        assert(newer.breaks.color == BreakSettings().color && newer.breaks.microEvery == BreakSettings().microEvery)

        // Wrong types in the keys Pulse has always written cost only those values too.
        let wrong = try! JSONDecoder().decode(AppState.Persisted.self, from: Data(#"{"enabled":7,"order":"x","alwaysOnTop":"yes","showOverlay":[],"showPet":false}"#.utf8))
        let fresh = AppState.Persisted()
        assert(wrong.enabled == fresh.enabled && wrong.order == fresh.order && wrong.alwaysOnTop == fresh.alwaysOnTop
               && wrong.showOverlay == fresh.showOverlay && wrong.showPet == false)

        // Anything Pulse can't read is copied before the next save can erase it, each version of the file once.
        let fm = FileManager.default
        let dir = fm.temporaryDirectory.appending(path: "pulse-state-\(UUID().uuidString)")
        try! fm.createDirectory(at: dir, withIntermediateDirectories: true)
        defer {
            try? fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path)
            try? fm.removeItem(at: dir)
        }
        let url = dir.appending(path: "state.json")
        func copies() -> [String] { try! fm.contentsOfDirectory(atPath: dir.path).filter { $0.hasPrefix("state-unreadable-") }.sorted() }
        func text(_ name: String) -> String { try! String(contentsOf: dir.appending(path: name), encoding: .utf8) }

        let none = AppState.Persisted.load(from: url)
        assert(none.settings.enabled == fresh.enabled && none.canReplace && copies().isEmpty, "no file: defaults, nothing to keep")

        let good = #"{"enabled":["claude"],"order":["claude"],"alwaysOnTop":false,"showOverlay":true}"#
        try! Data(good.utf8).write(to: url)
        let clean = AppState.Persisted.load(from: url)
        assert(clean.settings.enabled == [.claude] && clean.canReplace && copies().isEmpty, "a file read in full needs no copy")

        // Partly read: the rest of the settings are used, and the file is kept, whichever value it was.
        for (i, partial) in [
            ##"{"enabled":["claude"],"alwaysOnTop":false,"breakSettings":{"enabled":true,"ownIdeas":["Hum a tune","Stretch"],"color":"#112233"}}"##,
            #"{"enabled":["claude"],"alwaysOnTop":false,"limitAlerts":{"claude.weekly":782000000,"codex.weekly":"nope"}}"#,
            #"{"enabled":["claude"],"alwaysOnTop":false,"batterySettings":{"lowPercent":30}}"#,
            #"{"enabled":["claude","some-new-provider"],"alwaysOnTop":false}"#,
            #"{"enabled":["claude",{"id":"new"}],"alwaysOnTop":false}"#,
            #"{"enabled":["claude"],"alwaysOnTop":false,"dock":"some-new-edge"}"#,
        ].enumerated() {
            try! Data(partial.utf8).write(to: url)
            let before = copies()
            let loaded = AppState.Persisted.load(from: url)
            let added = copies().filter { !before.contains($0) }
            assert(!loaded.settings.alwaysOnTop && loaded.canReplace, "the readable values are used: \(partial)")
            assert(added.count == 1 && text(added[0]) == partial, "the file is copied as it was: \(partial)")
            assert(try! String(contentsOf: url, encoding: .utf8) == partial, "the file itself is left for the next save")
            _ = AppState.Persisted.load(from: url)
            assert(copies().count == before.count + 1, "another launch on the same file adds no second copy, case \(i)")
        }
        assert(fm.fileExists(atPath: url.path))
        let ideas = ##"{"breakSettings":{"enabled":true,"ownIdeas":["Hum a tune"],"color":"#112233"}}"##
        try! Data(ideas.utf8).write(to: url)
        let lost = AppState.Persisted.load(from: url).settings
        assert(lost.breaks.enabled && lost.breaks.color == "#112233" && lost.breaks.ownIdeas == "", "only the bad value goes")

        // Not settings at all: defaults, with the file kept, and a save afterwards can't touch the copy.
        for bad in ["{\"enabled\":[\"claude\"", "", "[1,2]", "\"just text\""] {
            try! Data(bad.utf8).write(to: url)
            let before = copies()
            let loaded = AppState.Persisted.load(from: url)
            let added = copies().filter { !before.contains($0) }
            assert(loaded.settings.alwaysOnTop == fresh.alwaysOnTop && loaded.settings.enabled == fresh.enabled && loaded.canReplace, "defaults for: \(bad)")
            assert(added.count == 1 && text(added[0]) == bad, "kept as it was: \(bad)")
            try! JSONEncoder().encode(loaded.settings).write(to: url, options: .atomic)   // the next save
            assert(text(added[0]) == bad, "a save can't touch it")
            assert(AppState.Persisted.load(from: url).settings.alwaysOnTop == fresh.alwaysOnTop && copies().count == before.count + 1, "the saved defaults read back in full")
        }

        // A file that's there but can't be opened may be perfectly good: it's left alone, and saves wait.
        try! Data(good.utf8).write(to: url)
        let count = copies().count
        try! fm.setAttributes([.posixPermissions: 0], ofItemAtPath: url.path)
        let closed = AppState.Persisted.load(from: url)
        try! fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        assert(!closed.canReplace && closed.settings.enabled == fresh.enabled && copies().count == count, "no copy, and no saving over it")
        assert(text("state.json") == good)

        // Nowhere to keep a copy: saves wait too, so the only copy isn't overwritten.
        try! Data(#"{"alwaysOnTop":false,"dock":"another-new-edge"}"#.utf8).write(to: url)
        try! fm.setAttributes([.posixPermissions: 0o500], ofItemAtPath: dir.path)
        let nowhere = AppState.Persisted.load(from: url)
        try! fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path)
        assert(!nowhere.canReplace && !nowhere.settings.alwaysOnTop && copies().count == count)
    }

    /// Settings' sidebar: every pane is there, in order, with a symbol that exists; a pane opened by name (Break
    /// settings… opens Breaks) selects its row; and a row chosen in the list opens its pane.
    @MainActor private static func checkSettingsPanes() {
        _ = NSApplication.shared
        // the layout itself fills whatever the window is, down to the minimum, so the pane can scroll
        let layout = NSHostingController(rootView: SettingsLayout(selection: .constant(.agents)) { Form { Text("pane") }.formStyle(.grouped) })
        for room in [600.0, 420, SettingsPane.minHeight] {
            assert(layout.sizeThatFits(in: CGSize(width: SettingsPane.sidebarWidth + 1 + SettingsPane.paneWidth, height: room)).height == room)
        }
        // The whole sidebar fits even with a test build's commit and a pending Login Items approval.
        let login = VStack(alignment: .leading, spacing: 6) {
            Toggle("Launch at login", isOn: .constant(true)).toggleStyle(.checkbox)
            Button("Allow Pulse in Login Items…") {}.controlSize(.small)
        }
        .padding(.horizontal, 10)
        let version = SettingsVersionFooter(info: ["CFBundleShortVersionString": "0.6.0", "PulseCommit": "a8dfd99-dirty"],
                                            canCheckForUpdates: true)
        let sidebar = NSHostingController(rootView: SettingsSidebar(selection: .constant(.appearance),
                                                                    footer: AnyView(login), versionFooter: AnyView(version)))
        let needs = sidebar.sizeThatFits(in: CGSize(width: SettingsPane.sidebarWidth, height: 0)).height
        assert(needs <= SettingsPane.minHeight, "the sidebar needs \(needs) pt, more than the shortest window")

        assert(SettingsPane.allCases.map(\.title) == ["Appearance", "Accounts", "Rings", "Battery", "Codex pet", "Agents", "Breaks"],
               "no General pane: Launch at login is under the sidebar's list")
        for pane in SettingsPane.allCases { assert(NSImage(systemSymbolName: pane.symbol, accessibilityDescription: nil) != nil, "\(pane.symbol) exists") }

        // captions take the theme's secondary ink: Gloss's grey in Gloss, as before; dark grey on Groove White
        var env = EnvironmentValues()
        assert(PulseSecondary().resolve(in: env) == PulsePalette.secondary.resolve(in: env), "Gloss's captions are Gloss's grey")
        env.pulseSkin = .grooveWhite
        assert(PulseSecondary().resolve(in: env) == PulseSkin.grooveWhite.secondary.resolve(in: env), "Groove White's captions are its own")
        assert(PulseSkin.grooveWhite.ink.secondary.contrast(with: PulseSkin.grooveWhite.groove!.slab) >= 4.5)

        // ↓ from Appearance reaches every pane in order and stops at Breaks; ↑ goes back and stops at Appearance
        var walked = [SettingsPane.appearance]
        for _ in 0 ..< 10 { walked.append(SettingsPane.allCases.moved(from: walked.last!, by: 1)) }
        assert(Array(walked.prefix(7)) == SettingsPane.allCases && walked.last == .breaks, "↓ reaches every pane: \(walked.map(\.title))")
        assert(SettingsPane.allCases.moved(from: .breaks, by: -6) == .appearance && SettingsPane.allCases.moved(from: .appearance, by: -1) == .appearance)

        // Scan the rendered selection and its label on both ends of the theme brightness range.
        final class Box: ObservableObject { @Published var pane = SettingsPane.appearance }
        struct Host: View {
            @ObservedObject var box: Box
            let scheme: ColorScheme
            var body: some View {
                SettingsSidebar(selection: $box.pane).frame(height: 600)
                    .background(scheme == .dark ? Color.black : .white)
                    .environment(\.colorScheme, scheme)
            }
        }
        for scheme in [ColorScheme.dark, .light] {
            let box = Box()
            let host = NSHostingView(rootView: Host(box: box, scheme: scheme))
            host.frame = NSRect(x: 0, y: 0, width: SettingsPane.sidebarWidth, height: 600)
            let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: scheme == .dark ? .darkAqua : .aqua)
            window.contentView = host
            var centres: [Int] = []
            for pane in SettingsPane.allCases {
                box.pane = pane
                for _ in 0 ..< 6 {
                    RunLoop.main.run(until: Date().addingTimeInterval(0.03))
                    host.layoutSubtreeIfNeeded()
                }
                let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
                host.cacheDisplay(in: host.bounds, to: rep)
                let scale = CGFloat(rep.pixelsHigh) / host.bounds.height
                func sample(_ x: Int, _ y: Int) -> NSColor {
                    rep.colorAt(x: Int(CGFloat(x) * scale), y: Int(CGFloat(y) * scale))!.usingColorSpace(.sRGB)!
                }
                // Clear space after the longest label, away from the keyboard outline.
                let rows = (0 ..< Int(host.bounds.height)).filter { y in
                    let c = sample(158, y)
                    let change = scheme == .dark ? c.redComponent : 1 - c.redComponent
                    return (0.04 ... 0.50).contains(change)
                        && abs(c.redComponent - c.greenComponent) < 0.015 && abs(c.redComponent - c.blueComponent) < 0.015
                }
                let samples = Set(rows)
                let interior = rows.filter { samples.contains($0 - 2) && samples.contains($0 + 2) }
                guard let first = interior.first, let last = interior.last else { fatalError("Missing neutral highlight for \(pane), \(scheme)") }
                assert(last - first < 40 && rows.count >= 14, "Expected one highlight for \(pane), \(scheme), got \(first)...\(last) (\(rows.count) samples)")
                let centre = (first + last) / 2
                centres.append(centre)
                func luminance(_ c: NSColor) -> CGFloat {
                    let rgb = Color(c).resolve(in: EnvironmentValues())
                    return CGFloat(0.2126 * rgb.linearRed + 0.7152 * rgb.linearGreen + 0.0722 * rgb.linearBlue)
                }
                let fill = luminance(sample(158, centre))
                let readable = (centre-7 ... centre+7).contains { y in
                    (42 ..< 125).contains { x in
                        let ink = luminance(sample(x, y))
                        return (max(fill, ink) + 0.05) / (min(fill, ink) + 0.05) >= 4.5
                    }
                }
                assert(readable, "Selected label must contrast with its fill: \(pane), \(scheme)")
            }
            let gaps = zip(centres.dropFirst(), centres).map { $0 - $1 }
            assert(gaps.allSatisfy { $0 > 0 && abs($0 - gaps[0]) <= 1 }, "Each pane highlights its own row")
            window.close()
        }

        let width = SettingsPane.sidebarWidth + 1 + SettingsPane.paneWidth

        // results people come back to (a theme import, a test push) outlive the pane they were shown in: the pane is
        // rebuilt each time it's chosen, so they're kept in SettingsResults, which a rebuilt pane reads
        let results = SettingsResults.shared
        final class Panes: ObservableObject { @Published var pane = SettingsPane.appearance }
        struct Switcher: View {
            @ObservedObject var panes: Panes
            let store: ThemeStore
            var body: some View {
                SettingsLayout(selection: $panes.pane) {
                    switch panes.pane {
                    case .appearance: AppearanceSettings(saved: .constant(AppState.Persisted()), themes: store)
                    case .agents: Form { AgentSettingsSection(settings: .constant(AgentSettings()), rexFound: false) }.formStyle(.grouped)
                    default: Form { BatterySettingsSection(settings: .constant(BatterySettings())) }
                    }
                }
            }
        }
        let scratch = FileManager.default.temporaryDirectory.appending(path: "panes-\(UUID().uuidString)")
        let panes = Panes(), store = ThemeStore(folder: scratch)
        let switcher = NSHostingView(rootView: Switcher(panes: panes, store: store))
        switcher.frame = NSRect(x: 0, y: 0, width: width, height: 600)
        let switchWindow = NSWindow(contentRect: switcher.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        switchWindow.contentView = switcher
        func spin() { for _ in 0 ..< 6 { RunLoop.main.run(until: Date().addingTimeInterval(0.03)); switcher.layoutSubtreeIfNeeded() } }
        spin()
        results.soundImport = "Added Bell. Choose it under Low sound or Critical sound."
        results.testPush = "Sent"
        let originalFrame = switchWindow.frame
        for pane in [SettingsPane.agents, .battery, .appearance, .agents, .appearance] {
            panes.pane = pane
            spin()
            assert(switchWindow.frame == originalFrame, "changing panes preserves the window frame")
        }
        assert(results.soundImport == "Added Bell. Choose it under Low sound or Critical sound." && results.testPush == "Sent", "results survive pane switches")
        assert(AppearanceSettings.showsOtherLookLink(mode: .auto), "Edit other look shows in Auto")
        assert(!AppearanceSettings.showsOtherLookLink(mode: .dark) && !AppearanceSettings.showsOtherLookLink(mode: .light),
               "Edit other look is hidden in Dark and Light")
        // Render the real AppearanceSettings view in Auto, Dark and Light and confirm the link button only exists in Auto.
        func renderedHasOtherLookLink(mode: AppearanceMode) -> Bool {
            var p = AppState.Persisted()
            p.themeChoice = ThemeChoice(mode: mode, light: "groove-white", dark: "classic-solid", classic: "classic-solid")
            let host = NSHostingView(rootView: AppearanceSettings(saved: .constant(p), themes: store)
                .frame(width: 460, height: 376).background(Color.black).environment(\.colorScheme, .dark))
            host.frame = NSRect(x: 0, y: 0, width: 460, height: 376)
            let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            win.appearance = NSAppearance(named: .darkAqua)
            win.contentView = host
            for _ in 0 ..< 6 { RunLoop.main.run(until: Date().addingTimeInterval(0.02)); host.layoutSubtreeIfNeeded() }
            defer { win.close() }
            let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
            host.cacheDisplay(in: host.bounds, to: rep)
            let scale = CGFloat(rep.pixelsHigh) / host.bounds.height
            // Right side of the "Dark look" heading row (x: 320..445, y: 65..125) holds the blue link only in Auto.
            var linkPixels = 0
            for y in Int(65 * scale) ..< Int(125 * scale) {
                for x in Int(320 * scale) ..< Int(445 * scale) {
                    guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                    if c.blueComponent > 0.6, c.blueComponent - c.redComponent > 0.25 { linkPixels += 1 }
                }
            }
            return linkPixels > 20
        }
        assert(renderedHasOtherLookLink(mode: .auto), "Edit other look link renders in Auto")
        assert(!renderedHasOtherLookLink(mode: .dark), "Edit other look link is absent in Dark")
        assert(!renderedHasOtherLookLink(mode: .light), "Edit other look link is absent in Light")
        // Finding 14: Battery sound import reports added, replaced, and rejected sounds with where to choose them.
        let soundDir = FileManager.default.temporaryDirectory.appending(path: "pulse-sounds-\(UUID().uuidString)")
        let soundSrc = FileManager.default.temporaryDirectory.appending(path: "pulse-sound-src-\(UUID().uuidString)")
        try! FileManager.default.createDirectory(at: soundSrc, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: soundDir); try? FileManager.default.removeItem(at: soundSrc) }
        let systemSound = URL(fileURLWithPath: "/System/Library/Sounds/Ping.aiff")
        let sampleSound = soundSrc.appending(path: "Chime.aiff")
        try! FileManager.default.copyItem(at: systemSound, to: sampleSound)
        let badSound = soundSrc.appending(path: "broken.mp3")
        try! Data("not audio".utf8).write(to: badSound)
        let addedSound = BatterySounds.importFiles([sampleSound], into: soundDir)
        assert(addedSound.added == ["Chime"] && addedSound.replaced.isEmpty && addedSound.rejected.isEmpty, "\(addedSound)")
        assert(addedSound.message.contains("Added Chime") && addedSound.message.contains("Low sound") && addedSound.message.contains("Critical sound"), addedSound.message)
        let replacedSound = BatterySounds.importFiles([sampleSound, badSound], into: soundDir)
        assert(replacedSound.replaced == ["Chime"] && replacedSound.rejected == ["broken.mp3"], "\(replacedSound)")
        assert(replacedSound.message.contains("Replaced Chime") && replacedSound.message.contains("Couldn't import broken.mp3"), replacedSound.message)
        // Finding 16: switched-off accounts show as Off and never offer Retry (which refreshAll would skip).
        let grokErr = AccountSnapshot(id: .grok, displayName: "Grok", planLabel: "SuperGrok",
                                      health: .providerError, windows: [], fetchedAt: .now, source: .officialUsagePage)
        assert(SettingsView.accountControl(for: .grok, enabled: true, snapshot: grokErr) == .retry,
               "enabled errored Grok offers Retry")
        assert(SettingsView.accountControl(for: .grok, enabled: false, snapshot: grokErr) != .retry,
               "disabled Grok must not offer Retry when refreshAll skips it")
        assert(SettingsView.accountSubtitle(enabled: false, control: .none, snapshot: grokErr) == "Off",
               "disabled Grok row shows Off")
        let agedGrok = AccountSnapshot(id: .grok, displayName: "Grok", planLabel: "SuperGrok",
                                       health: .ok, windows: [], fetchedAt: .now.addingTimeInterval(-900), source: .officialUsagePage)
        assert(SettingsView.accountControl(for: .grok, enabled: true, snapshot: agedGrok) == .disconnect,
               "aged .ok Grok web reading must keep Disconnect")
        assert(SettingsView.accountControl(for: .grok, enabled: false, snapshot: agedGrok) == .disconnect,
               "aged .ok Grok web reading must keep Disconnect when disabled")
        assert(SettingsView.accountSubtitle(enabled: true, control: .disconnect, snapshot: agedGrok.displaySnapshot())?.hasPrefix("Stale — last updated") == true,
               "aged .ok Grok subtitle still reports stale")
        // 2027-01-01: Antigravity's row told the owner to click a Refresh that wasn't there
        let agyOut = AccountSnapshot(id: .antigravity, displayName: "Antigravity", planLabel: "Google",
                                     health: .needsAuth, windows: [], fetchedAt: .now, source: .cliStatus, detail: AntigravityAdapter.signIn)
        assert(SettingsView.accountControl(for: .antigravity, enabled: true, snapshot: agyOut) == .checkAgain)
        assert(SettingsView.accountControl(for: .antigravity, enabled: false, snapshot: agyOut) == .label("via Antigravity CLI"),
               "a switched-off account isn't checked, so it offers no check")
        var agyFine = agyOut; agyFine.health = .ok
        assert(SettingsView.accountControl(for: .antigravity, enabled: true, snapshot: agyFine) == .label("via Antigravity CLI"))
        let claudeOffControl = SettingsView.accountControl(for: .claude, enabled: false, snapshot: nil)
        assert(claudeOffControl == .connect)
        let claudeOffSub = SettingsView.accountSubtitle(enabled: false, control: claudeOffControl, snapshot: nil)
        assert(claudeOffSub?.contains("Off") == true && claudeOffSub?.contains("switched on") == true,
               "disabled connectable account says readings start when switched on: \(String(describing: claudeOffSub))")
        // Finding 17: Reset remembered approvals is disabled when empty and clears nothing until confirmed.
        let suiteName = "io.github.tommyent.pulse.check.\(UUID().uuidString)"
        let checkDefaults = UserDefaults(suiteName: suiteName)!
        defer { checkDefaults.removePersistentDomain(forName: suiteName) }
        let approvals = PetApprovals()
        approvals.defaults = checkDefaults
        let resetModel = PetApprovalsResetModel(approvals: approvals)
        assert(!resetModel.canReset && approvals.rememberedCount == 0, "Reset is disabled when nothing is stored")
        resetModel.requestReset()
        assert(!resetModel.confirming, "requestReset does nothing when empty")
        let req = PetApproval(id: "r1", method: "item/commandExecution/requestApproval",
                              params: ["threadId": "t1", "command": "git status", "cwd": "/tmp"], item: nil)!
        approvals.remember(req)
        assert(approvals.rememberedCount == 1 && resetModel.canReset, "Reset enables once an approval is remembered")
        resetModel.requestReset()
        assert(resetModel.confirming && approvals.rememberedCount == 1 && approvals.isRemembered(req),
               "requestReset asks for confirmation and does not clear before confirming")
        resetModel.cancelReset()
        assert(!resetModel.confirming && approvals.rememberedCount == 1 && approvals.isRemembered(req),
               "cancel leaves remembered approvals intact")
        resetModel.requestReset()
        resetModel.confirmReset()
        assert(!resetModel.confirming && approvals.rememberedCount == 0 && !approvals.isRemembered(req) && !resetModel.canReset,
               "confirming clears remembered approvals and disables Reset again")
        assert(resetModel.resultMessage?.contains("Cleared 1 remembered approval") == true,
               "reports completion after reset: \(String(describing: resetModel.resultMessage))")
        // Finding 19: a refused Login Items change keeps its status and surfaces the error reason (never touches real SMAppService).
        struct FakeLoginError: LocalizedError {
            let errorDescription: String?
        }
        var fakeStatus = SMAppService.Status.notRegistered
        let loginController = LoginItemController(
            readStatus: { fakeStatus },
            setRegistered: { on in
                if on { throw FakeLoginError(errorDescription: "Operation not permitted by Login Items.") }
                fakeStatus = .notRegistered
            })
        assert(loginController.status == .notRegistered && loginController.errorMessage == nil)
        loginController.setEnabled(true)
        assert(loginController.status == .notRegistered, "refused register keeps status unchecked")
        assert(loginController.errorMessage == "Operation not permitted by Login Items.",
               "refused register shows its reason: \(String(describing: loginController.errorMessage))")
        loginController.setEnabled(false)
        assert(loginController.errorMessage == nil, "a succeeding update clears the previous error")
        // Finding 21: dependent controls disable when their parent switch is off, except the three named exceptions.
        assert(!SettingsView.ringsAlwaysOnTopEnabled(showOverlay: false) && !SettingsView.ringsPeekEnabled(showOverlay: false),
               "Rings dependent controls disable when desktop rings are off")
        assert(SettingsView.ringsAlwaysOnTopEnabled(showOverlay: true) && SettingsView.ringsPeekEnabled(showOverlay: true))
        assert(SettingsView.ringsShowRemainingEnabled(showOverlay: false),
               "Show what's left stays enabled when desktop rings are off (menu bar reads it)")
        assert(!BatterySettingsSection.alertSoundsEnabled(alerts: false) && !BatterySettingsSection.pushoverEnabled(alerts: false, configured: true),
               "Battery alert sounds and Pushover disable when alerts are off")
        assert(BatterySettingsSection.alertSoundsEnabled(alerts: true) && BatterySettingsSection.pushoverEnabled(alerts: true, configured: true))
        assert(BatterySettingsSection.thresholdsEnabled(alerts: false),
               "Battery thresholds stay enabled when alerts are off (ring colour uses them)")
        var breaksOff = BreakSettings()
        breaksOff.enabled = false
        breaksOff.longEnabled = true
        breaksOff.ideas = true
        assert(!BreakSettingsSection.microBreakEnabled(breaksOff) && !BreakSettingsSection.longBreakSwitchEnabled(breaksOff)
               && !BreakSettingsSection.longBreakIntervalEnabled(breaksOff) && !BreakSettingsSection.scheduleOptionsEnabled(breaksOff)
               && !BreakSettingsSection.breakScreenEnabled(breaksOff) && !BreakSettingsSection.partyModeEnabled(breaksOff)
               && !BreakSettingsSection.ideasSwitchEnabled(breaksOff) && !BreakSettingsSection.ideasControlsEnabled(breaksOff),
               "Breaks controls disable when reminders are off")
        assert(BreakSettingsSection.historyEnabled(breaksOff),
               "Break history stays enabled when reminders are off")
        var longOff = BreakSettings()
        longOff.enabled = true
        longOff.longEnabled = false
        longOff.ideas = false
        assert(BreakSettingsSection.microBreakEnabled(longOff) && BreakSettingsSection.longBreakSwitchEnabled(longOff),
               "micro break and long break switch stay enabled when reminders are on")
        assert(!BreakSettingsSection.longBreakIntervalEnabled(longOff),
               "long break interval disables when long breaks are off")
        assert(BreakSettingsSection.ideasSwitchEnabled(longOff) && !BreakSettingsSection.ideasControlsEnabled(longOff),
               "Ideas level and editor disable when Ideas switch is off")
        // Fix D: rendered Breaks with reminders off must apply a single 0.45 opacity to Long break intervals
        // (matching Micro break, never double-dimmed) and keep the clickable "Get Rex…" link at full strength.
        func renderBreaks(_ settings: BreakSettings, rexFound: Bool) -> NSBitmapImageRep {
            let view = Form { BreakSettingsSection(settings: .constant(settings), rexFoundOverride: rexFound) }
                .formStyle(.grouped).scrollContentBackground(.hidden)
                .frame(width: 460, height: 640).background(Color.black).environment(\.colorScheme, .dark)
            let host = NSHostingView(rootView: view)
            host.frame = NSRect(x: 0, y: 0, width: 460, height: 640)
            let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            win.appearance = NSAppearance(named: .darkAqua)
            win.contentView = host
            for _ in 0 ..< 8 { RunLoop.main.run(until: Date().addingTimeInterval(0.02)); host.layoutSubtreeIfNeeded() }
            let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
            host.cacheDisplay(in: host.bounds, to: rep)
            win.close()
            return rep
        }
        func peakBrightness(_ rep: NSBitmapImageRep, xRange: Range<Int>, yRange: Range<Int>) -> CGFloat {
            let scale = CGFloat(rep.pixelsHigh) / 640.0
            var peak: CGFloat = 0
            for y in Int(CGFloat(yRange.lowerBound) * scale) ..< Int(CGFloat(yRange.upperBound) * scale) {
                for x in Int(CGFloat(xRange.lowerBound) * scale) ..< Int(CGFloat(xRange.upperBound) * scale) {
                    guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                    peak = max(peak, max(c.redComponent, c.greenComponent, c.blueComponent))
                }
            }
            return peak
        }
        func peakLinkBlue(_ rep: NSBitmapImageRep, yRange: Range<Int>) -> CGFloat {
            let scale = CGFloat(rep.pixelsHigh) / 640.0
            var peak: CGFloat = 0
            for y in Int(CGFloat(yRange.lowerBound) * scale) ..< Int(CGFloat(yRange.upperBound) * scale) {
                for x in Int(20 * scale) ..< Int(440 * scale) {
                    guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                    if c.blueComponent - c.redComponent > 0.15 { peak = max(peak, c.blueComponent) }
                }
            }
            return peak
        }
        var offBreaks = BreakSettings()
        offBreaks.enabled = false
        offBreaks.longEnabled = false
        var onBreaks = BreakSettings()
        onBreaks.enabled = true
        let repOff = renderBreaks(offBreaks, rexFound: false)
        let repOn = renderBreaks(onBreaks, rexFound: false)
        // Micro break "every" (y ~ 80..112) vs Long break "every" (y ~ 120..155) in x 210..330: both must match at ~0.45 opacity (not ~0.20).
        let microPeak = peakBrightness(repOff, xRange: 210..<330, yRange: 80..<112)
        let longPeak = peakBrightness(repOff, xRange: 210..<330, yRange: 120..<155)
        assert(microPeak > 0.30 && longPeak > 0.30 && abs(microPeak - longPeak) < 0.08,
               "Long break interval must have single opacity matching Micro break (not double-dimmed): micro=\(microPeak) long=\(longPeak)")
        // "Get Rex…" link in Break screen → Show agents (y ~ 480..620) must stay at full strength even when reminders are off.
        let linkOff = peakLinkBlue(repOff, yRange: 480..<630)
        let linkOn = peakLinkBlue(repOn, yRange: 480..<630)
        assert(linkOn > 0.75 && linkOff > 0.75 && abs(linkOn - linkOff) < 0.08,
               "Get Rex… link must stay full strength when reminders are off: on=\(linkOn) off=\(linkOff)")
        // Fix F: inspect the real live Rings Toggle controls (NSSwitch.isEnabled) when desktop rings are off vs on.
        func ringSwitchStates(showOverlay: Bool) -> [Bool] {
            var p = AppState.Persisted()
            p.showOverlay = showOverlay
            let host = NSHostingView(rootView: Form { Section { RingsSettingsSection(saved: .constant(p)) } }
                .formStyle(.grouped).frame(width: 460, height: 420))
            host.frame = NSRect(x: 0, y: 0, width: 460, height: 420)
            let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            win.contentView = host
            for _ in 0 ..< 8 { RunLoop.main.run(until: Date().addingTimeInterval(0.02)); host.layoutSubtreeIfNeeded() }
            defer { win.close() }
            func switches(in v: NSView) -> [NSSwitch] {
                ((v as? NSSwitch).map { [$0] } ?? []) + v.subviews.flatMap(switches)
            }
            // AppKit view y=0 is at the bottom, so higher y in host coordinates is higher on screen (top-to-bottom).
            return switches(in: host)
                .sorted { $0.convert($0.bounds, to: host).midY > $1.convert($1.bounds, to: host).midY }
                .map(\.isEnabled)
        }
        let ringsOffControls = ringSwitchStates(showOverlay: false)
        assert(ringsOffControls == [true, false, false, true],
               "Rings live controls with desktop rings off must be [Show=on, AlwaysOnTop=off, Peek=off, ShowWhatsLeft=on]: \(ringsOffControls)")
        let ringsOnControls = ringSwitchStates(showOverlay: true)
        assert(ringsOnControls == [true, true, true, true],
               "Rings live controls with desktop rings on must all be enabled: \(ringsOnControls)")
        switchWindow.close()
    }

    /// Skins are plain values with fixed keys, so a skin can later come from a JSON file; the setting picks one by name.
    @MainActor private static func checkSkins() {
        let p = try! JSONDecoder().decode(AppState.Persisted.self, from: Data(#"{"enabled":[],"order":[],"alwaysOnTop":true,"showOverlay":true}"#.utf8))
        let themes = ThemeStore.shared   // the built-ins only: nothing read from a folder here
        assert(p.skin == nil && themes.skin(p.themeChoice) == .classic, "a state from before skins stays Gloss")
        var groove = AppState.Persisted()
        groove.skin = "groove"
        let reread = try! JSONDecoder().decode(AppState.Persisted.self, from: JSONEncoder().encode(groove))
        themes.setSystem(.dark)
        assert(reread.skin == "groove" && themes.skin(reread.themeChoice) == .groove, "Groove stays picked after a relaunch")
        let unknown = ThemeChoice(mode: .auto, light: "a-skin-this-version-lacks", dark: "a-skin-this-version-lacks", classic: "classic-solid")
        assert(themes.skin(unknown) == .classic && themes.theme(for: .dark, in: unknown).id == "classic-solid",
               "an unknown theme draws, and shows as, the person's fallback (Glass or Gloss)")

        for (id, file) in PulseThemeFile.builtIn {
            let json = try! JSONEncoder().encode(file)
            assert(try! JSONDecoder().decode(PulseThemeFile.self, from: json) == file, "\(file.name) survives JSON")

            let skin = file.look, ground = skin.groove?.slab ?? skin.surface
            let mark = ThemeFileWarning.mark(on: skin)
            assert(mark.contrast(with: ground) >= 3, "\(id): warning mark must reach 3:1")
            let warning = ThemeFileWarning(text: "sea.json can't be used: colours.track is missing")
                .environment(\.pulseSkin, skin).padding(6).background(ground.color)
            let renderer = ImageRenderer(content: warning)
            renderer.scale = 2
            let bitmap = NSBitmapImageRep(cgImage: renderer.cgImage!)
            var red = 0, orange = 0
            for y in 0..<bitmap.pixelsHigh {
                for x in 0..<bitmap.pixelsWide {
                    let c = bitmap.colorAt(x: x, y: y)!.usingColorSpace(.sRGB)!
                    let (r, g, b) = (c.redComponent, c.greenComponent, c.blueComponent)
                    if r > 0.3, r > 2.5 * g, r > 2.5 * b { red += 1 }
                    if r > 0.3, (0.4...0.75).contains(g / r), b < 0.25 * r { orange += 1 }
                }
            }
            assert(red == 0 && orange > 20, "\(id): expected an orange warning mark and no alert red")
        }
        let file = try! JSONSerialization.jsonObject(with: JSONEncoder().encode(PulseThemeFile.groove)) as! [String: Any]
        assert(file["name"] as? String == "Groove" && file["appearance"] as? String == "dark" && file["format"] as? Int == 1)
        let accents = file["accents"] as! [String: Any], g = file["groove"] as! [String: Any]
        assert(accents["claude"] as? String == "#CF7C5E" && accents["antigravity2"] as? String == "#79AAD2", "colours are hex strings")
        assert((g["wall"] as? [Any])?.count == 5 && (g["wall"] as! [Any])[3] as? String == "#000000", "shadows are [x, y, blur, colour, opacity]")
        assert((g["outer"] as? [String: Any])?["channel"] as? Double == 16, "depths are numbers")
        // a theme file with a bad colour or shadow is refused, not drawn black
        let broken = String(data: try! JSONEncoder().encode(PulseThemeFile.groove), encoding: .utf8)!
        assert((try? JSONDecoder().decode(PulseThemeFile.self, from: Data(broken.replacingOccurrences(of: "#CF7C5E", with: "#CF7C5").utf8))) == nil)
        assert((try? JSONDecoder().decode(PulseThemeFile.self, from: Data(broken.replacingOccurrences(of: "[4.4,4.4,3.2,\"#000000\",0.8]", with: "[4.4,4.4,\"#000000\",0.8]").utf8))) == nil)

        // Gloss's colours are exactly the values in the code before skins with ClassicColours.patch (ClassicRenderChecks.sh
        // compares whole renders)
        let env = EnvironmentValues()
        func same(_ a: Color, _ b: Color) -> Bool { a.resolve(in: env) == b.resolve(in: env) }
        let c = PulseSkin.classic
        assert(same(c.accent(.claude), Color(.displayP3, red: 1.0, green: 0.40, blue: 0.16)))
        assert(same(c.accent(.codex), Color(.displayP3, red: 0.08, green: 0.32, blue: 1.0)))
        assert(same(c.accent(.grok), Color(.displayP3, red: 1.0, green: 0.72, blue: 0.10)))
        assert(same(c.accent(.antigravity), Color(.displayP3, red: 0.46, green: 0.16, blue: 0.98)))
        assert(same(c.accent(.antigravity, pool: 1), Color(.displayP3, red: 0.20, green: 0.80, blue: 0.95)))
        assert(same(c.surface.color, Color(.sRGB, red: 6.0 / 255, green: 6.0 / 255, blue: 8.0 / 255, opacity: 1)))
        assert(same(c.track.color, Color(.sRGB, red: 48.0 / 255, green: 48.0 / 255, blue: 51.0 / 255, opacity: 1)))
        assert(same(c.secondary, Color(.sRGB, red: 0.9, green: 0.9, blue: 0.9, opacity: 1)))
        assert(c.groove == nil && AccountID.codex.accent == c.accent(.codex))
        // the colour forms a skin file can use, and ones it can't
        for good in ["#FF6629", "#FF662980", "p3:#FF6629", "srgb:0.07,0.07,0.08", "p3:1,0.40,0.16", "0.5,0.5,0.5,0.25"] {
            assert((try? SkinColor(good)) != nil, "\(good) is a colour")
        }
        for bad in ["#+12345", "#FF66", "FF6629", "p3:1,0.4", "srgb:1.2,0,0", "srgb:-0.1,0,0", "p3:1,0.4,0.16,1,1", "lab:1,2,3"] {
            assert((try? SkinColor(bad)) == nil, "\(bad) is refused")
        }

        // Increase Contrast: full colours, white ink, nothing shading the colour
        let contrast = themes.skin(ThemeChoice(mode: .dark, light: "groove-white", dark: "groove"), contrast: .increased)
        assert(contrast.accents == PulseSkin.classic.accents && contrast.groove?.wall == nil && contrast.ink.primary == "#FFFFFF")
        assert(contrast.groove?.raise == PulseSkin.groove.groove?.raise, "the slab keeps its shape")

        // A Groove bar at 0 shows no fill, not a dot; at 50 the fill starts at the slot's left end
        for (value, lit) in [(0.0, false), (50, true)] {
            let bar = ImageRenderer(content: GrooveBar(groove: PulseSkin.groove.groove!, value: value, colour: Color(rgb: 0xFF0000))
                .frame(width: 200).padding(8).background(Color.black))
            bar.scale = 2
            let image = bar.cgImage!
            let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: image.width * 4,
                                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)!
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            // the dot's middle: 8 pt padding, 2 pt inset, half the 6 pt fill, at 2x
            let pixel = context(ctx, x: (8 + 2 + 3) * 2, y: image.height / 2, width: image.width)
            assert((pixel[0] > 150) == lit, "Groove bar at \(value): \(pixel)")
        }

        // A Groove ring's empty channel is its dark floor, not Gloss's grey track, over a light backdrop too
        let renderer = ImageRenderer(content: RingView(account: .claude, percent: 0, size: 52, showPercent: false).padding(8).background(Color.white)
            .environment(\.colorScheme, .dark).environment(\.pulseSkin, .groove))
        renderer.scale = 2
        let image = renderer.cgImage!
        let context = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                                bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)!
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        // mid-channel on the right: the centre of the ring plus 46.5 of its 100 units, at 2x
        let x = Int((8 + 26 + 0.465 * 52) * 2), y = image.height / 2
        let floor = Array(UnsafeBufferPointer(start: context.data!.assumingMemoryBound(to: UInt8.self).advanced(by: (y * image.width + x) * 4), count: 4))
        assert(floor[3] == 255 && floor[0] < 30 && floor[1] < 30 && floor[2] < 30, "an empty Groove channel is dark and opaque: \(floor)")
    }

    /// Orientation on the rail and wallpaper coverage under the menu material.
    @MainActor private static func checkWallpaperRendering() {
        func bitmap(_ w: Int, _ h: Int) -> CGContext {
            CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                      space: CGColorSpace(name: CGColorSpace.sRGB)!,
                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)!
        }
        let source = bitmap(24, 96)
        source.setFillColor(red: 1, green: 0, blue: 0, alpha: 1)
        source.fill(CGRect(x: 0, y: 48, width: 24, height: 48))
        source.setFillColor(red: 0, green: 0, blue: 1, alpha: 1)
        source.fill(CGRect(x: 0, y: 0, width: 24, height: 48))
        let layer = WallpaperLayer(level: .liquid, picture: source.makeImage(), reading: nil,
                                   shape: Rectangle(), crop: WallpaperCrop(rotated: true))
        let rendered = ImageRenderer(content: layer.frame(width: 96, height: 24)).cgImage!
        let result = bitmap(96, 24)
        result.draw(rendered, in: CGRect(x: 0, y: 0, width: 96, height: 24))
        let left = context(result, x: 20, y: 12, width: 96)
        let right = context(result, x: 76, y: 12, width: 96)
        assert(left[0] > 240 && left[2] < 15 && right[0] < 15 && right[2] > 240,
               "the top of the upright wallpaper maps to the left of the rail: \(left), \(right)")

        source.setFillColor(gray: 1, alpha: 1)
        source.fill(CGRect(x: 0, y: 0, width: 24, height: 96))
        let menu = WallpaperLayer(level: .liquid, picture: source.makeImage(), reading: nil, shape: Rectangle())
        let bright = ImageRenderer(content: menu.frame(width: 96, height: 24).background(.black)).cgImage!
        result.draw(bright, in: CGRect(x: 0, y: 0, width: 96, height: 24))
        for (x, y) in [(48, 0), (48, 23), (0, 12), (95, 12)] {
            let pixel = context(result, x: x, y: y, width: 96)
            assert(pixel == [255, 255, 255, 255], "wallpaper reaches each edge of the menu surface")
        }

        // An existing saved rail selection also drives the wide card and tall menu at their own aspect ratios.
        let crop = WallpaperCrop(focus: CGPoint(x: 0.2, y: 0.18), zoom: 2.72, rotated: true)
        let glass = GlassSetting(level: .liquid, wallpaper: "pulse", wallpaperCrop: crop, light: false)
        let picture = Wallpaper.picture(glass)!.image
        for (width, height) in [(40, 180), (180, 64), (80, 190)] {
            let surface = Color.clear.frame(width: CGFloat(width), height: CGFloat(height))
                .pulseSurface(in: Rectangle(), bordered: false).environment(\.glassSetting, glass)
            let expected = WallpaperLayer(level: .liquid, picture: picture, reading: nil, shape: Rectangle(), crop: crop)
            func samples(_ view: some View) -> [[UInt8]] {
                let cg = ImageRenderer(content: view.frame(width: CGFloat(width), height: CGFloat(height))).cgImage!
                let buffer = bitmap(width, height)
                buffer.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))
                return [1, 2, 3].map { n in context(buffer, x: width * n / 4, y: height * n / 4, width: width) }
            }
            assert(samples(surface) == samples(expected), "every linked surface must render the selected detail")
            let centered = WallpaperLayer(level: .liquid, picture: picture, reading: nil, shape: Rectangle())
            assert(samples(expected) != samples(centered), "the chosen fixture must distinguish a centered crop")
        }

        // ImageRenderer checks the wallpaper and veil. The native material needs a live window.
        let edge = bitmap(512, 512)
        edge.setFillColor(gray: 0, alpha: 1)
        edge.fill(CGRect(x: 0, y: 0, width: 512, height: 512))
        edge.setFillColor(gray: 1, alpha: 1)
        edge.fill(CGRect(x: 256, y: 0, width: 256, height: 512))
        let edgeImage = edge.makeImage()!
        func transition(_ level: GlassLevel, width: Int, height: Int) -> Int {
            let surface = WallpaperLayer(level: level, picture: edgeImage, reading: nil, shape: Rectangle(),
                                         crop: WallpaperCrop(zoom: 2), usesWallpaperFinish: true)
            let cg = ImageRenderer(content: surface.frame(width: CGFloat(width), height: CGFloat(height))).cgImage!
            let buffer = bitmap(width, height)
            buffer.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))
            let row = (0..<width).map { Int(context(buffer, x: $0, y: height / 2, width: width)[0]) }
            let dark = row[width / 4], bright = row[3 * width / 4]
            assert(bright - dark > 150, "both sides of the wallpaper edge stay visible in \(level): \(dark), \(bright)")
            let threshold = (bright - dark) / 10
            return row.filter { $0 > dark + threshold && $0 < bright - threshold }.count
        }
        let resting = GlassLevel.allCases.map { transition($0, width: 96, height: 320) }
        let hovered = GlassLevel.allCases.map { transition($0, width: 192, height: 640) }
        assert(resting.allSatisfy { $0 <= 2 }, "the wallpaper edge stays sharp in every finish: \(resting)")
        for (small, big) in zip(resting, hovered) {
            assert(abs(2 * small - big) <= 2, "hover must retain the finish of the same source detail: \(resting), \(hovered)")
        }

        // A label on difficult pixels gets an outline. The same label on legible pixels leaves its background alone.
        for lightInk in [true, false] {
            func label(_ outline: Bool, matchingInk: Bool) -> [UInt8] {
                let ink = lightInk ? Color.white : .black
                let contrasting = lightInk ? Color.black : .white
                let view = Text("98%").foregroundStyle(ink).frame(width: 80, height: 30)
                    .backgroundPreferenceValue(Text.LayoutKey.self) { labels in
                        if outline { WallpaperLabelContrast(labels: labels, lightInk: lightInk) }
                    }
                    .background(matchingInk ? ink : contrasting)
                let renderer = ImageRenderer(content: view)
                renderer.scale = 2
                let cg = renderer.cgImage!
                let buffer = bitmap(cg.width, cg.height)
                buffer.draw(cg, in: CGRect(x: 0, y: 0, width: cg.width, height: cg.height))
                return Array(UnsafeBufferPointer(start: buffer.data!.assumingMemoryBound(to: UInt8.self), count: buffer.bytesPerRow * cg.height))
            }
            let helped = label(true, matchingInk: true), plain = label(false, matchingInk: true)
            assert(zip(helped, plain).contains { abs(Int($0) - Int($1)) > 70 }, "the outline distinguishes otherwise invisible letters")
            assert(helped.prefix(160 * 4 * 5) == plain.prefix(160 * 4 * 5), "clear wallpaper above the letters stays untouched")
            assert(label(true, matchingInk: false) == label(false, matchingInk: false), "legible letters receive no visible outline")
        }
    }

    private static func context(_ ctx: CGContext, x: Int, y: Int, width: Int) -> [UInt8] {
        Array(UnsafeBufferPointer(start: ctx.data!.assumingMemoryBound(to: UInt8.self).advanced(by: (y * width + x) * 4), count: 4))
    }

    @MainActor private static func checkArrivalPulse() {
        let now = Date()
        let state = AppState(fileExists: { _ in false }, schedulePoll: { _ in })
        state.arrived("agents")
        state.arrived("inbox")
        assert(state.arrival("agents") != nil && state.arrival("inbox") != nil)
        state.clearArrival("agents")
        assert(state.arrival("agents") == nil && state.arrival("inbox") != nil)
        state.clearArrival("inbox")
        assert(state.arrival("inbox") == nil)

        let working = AgentBoard([BreakAgent(id: "w1", app: .claude, blocked: false)], now: now)
        let waiting = AgentBoard([BreakAgent(id: "b1", app: .claude, blocked: true, since: now)], now: now)
        let failed = AgentBoard([BreakAgent(id: "f1", app: .codex, blocked: false, failed: true, since: now)], now: now)
        assert(AgentsRing.pulseSince(working, arrived: now) == nil, "quiet agents ring must not pulse")
        assert(AgentsRing.pulseSince(waiting, arrived: now) == now)
        assert(AgentsRing.pulseSince(failed, arrived: now) == now)

        assert(!ArrivalPulse.isActive(since: now, colour: nil, running: true), "uncoloured ring must never pulse")
        assert(!ArrivalPulse.isActive(since: nil, colour: .orange, running: true))
        assert(!ArrivalPulse.isActive(since: now, colour: .orange, running: false))
        assert(ArrivalPulse.isActive(since: now, colour: .orange, running: true))
        assert(ArrivalPulse.shadowColour(for: nil) == .clear, "no .primary glow fallback when uncoloured")
        assert(ArrivalPulse.shadowColour(for: .orange) == .orange)

        assert(InboxBoard().tone?.colour == nil, "empty Inbox board has no colour")
        assert(InboxBoard.sample(now: now, holding: false).tone?.colour == .orange)
        assert(InboxBoard.sample(now: now, holding: true).tone?.colour == .teal)
        let stopped = InboxBoard(list: Data(#"{"sections":[{"id":"stopped","threads":[{"thread_id":"s1"}]}]}"#.utf8))
        assert(stopped?.tone?.colour == .red)
    }

    @MainActor private static func checkTrackRendering() {
        for appearance in [PulseAppearance.glass, .solid] {
            for background in [Color.black, .white] {
                for size: CGFloat in [28, 52] {
                    let views = [
                        AnyView(RingView(account: .claude, percent: 0, size: size, showPercent: false)),
                        AnyView(BatteryRing(reading: BatteryReading(percent: 0, onAC: false, minutesLeft: nil),
                                            level: .critical, size: size, showPercent: false))
                    ]
                    for view in views {
                        let renderer = ImageRenderer(content: view.padding(4).background(background)
                            .environment(\.colorScheme, .dark).environment(\.pulseAppearance, appearance))
                        renderer.scale = 2
                        let image = renderer.cgImage!
                        let context = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                                                bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue)!
                        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
                        let pixel = context.data!.assumingMemoryBound(to: UInt8.self).advanced(by: ((image.height / 2) * image.width + 10) * 4)
                        let sample = Array(UnsafeBufferPointer(start: pixel, count: 4))
                        assert(sample == [48, 48, 51, 255],
                               "ring and battery tracks must be the one fixed track grey, opaque in both looks and sizes over any backdrop: \(sample)")
                        let edgeX = Int(ceil(8 - size * 0.12))
                        let edgePixel = context.data!.assumingMemoryBound(to: UInt8.self)
                            .advanced(by: ((image.height / 2) * image.width + edgeX) * 4)
                        let edge = Array(UnsafeBufferPointer(start: edgePixel, count: 4))
                        assert(edge == [48, 48, 51, 255],
                               "the outer track must remain the plain track grey without a light keyline: \(edge)")
                    }
                }
            }
        }
    }
}
