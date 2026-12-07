import AppKit
import SwiftUI
import UniformTypeIdentifiers
#if canImport(PulseCore)
import PulseCore
#endif

struct ThemeFileWarning: View {
    let text: String
    @Environment(\.pulseSkin) private var skin

    static func mark(on skin: PulseSkin) -> SkinColor {
        (skin.groove?.slab ?? skin.surface).luminance > 0.18 ? "#B35C00" : "#FF9F0A"
    }

    var body: some View {
        let mark = Text("⚠︎").foregroundStyle(Self.mark(on: skin).color)
        Text("\(mark) \(text)").foregroundStyle(.pulseSecondary)
    }
}

extension AppState.Persisted {
    func glass(for theme: PulseTheme, slot: ColorScheme) -> GlassSetting? {
        guard theme.id != "classic-solid", let glassLevel else { return nil }
        let focus = slot == .light ? railFocusLight : railFocusDark
        let zoom = slot == .light ? railZoomLight : railZoomDark
        let rotated = slot == .light ? railRotatedLight : railRotatedDark
        return GlassSetting(level: glassLevel, wallpaper: slot == .light ? wallpaperLight : wallpaperDark,
                            wallpaperCrop: WallpaperCrop(focus: focus ?? WallpaperCrop.middle, zoom: zoom ?? 1, rotated: rotated ?? false), light: slot == .light)
    }

    mutating func setRailCrop(_ crop: WallpaperCrop, light: Bool) {
        let focus = crop.focus == WallpaperCrop.middle ? nil : crop.focus
        let zoom = crop.zoom == 1 ? nil : crop.zoom
        if light {
            railFocusLight = focus
            railZoomLight = zoom
            railRotatedLight = crop.rotated ? true : nil
        } else {
            railFocusDark = focus
            railZoomDark = zoom
            railRotatedDark = crop.rotated ? true : nil
        }
    }
}

struct AppearanceSettings: View {
    @Binding var saved: AppState.Persisted
    @ObservedObject var themes: ThemeStore
    var railSize: () -> CGSize = { .zero }
    @Environment(\.colorScheme) private var windowScheme
    @State private var crop: CropSelection?
    @State private var editing: ColorScheme?
    @State private var browsesThemes = false
    @State private var pendingImport: ThemeImportBatch?
    @State private var pictureError: String?
    @State private var isDropTarget = false

    // Native segments choose their label ink from the tint before blending it with the theme.
    private var selectionTint: Color {
        windowScheme == .dark ? Color(white: 0.34).opacity(0.55) : .white.opacity(0.02)
    }
    private var active: ColorScheme { themes.mode(saved.themeChoice) }
    private var slot: ColorScheme { editing ?? active }
    private var light: Bool { slot == .light }
    private var name: String { light ? "Light" : "Dark" }
    private var theme: PulseTheme { themes.theme(for: slot, in: saved.themeChoice) }

    static func showsOtherLookLink(mode: AppearanceMode) -> Bool { mode == .auto }
    static let maxContentWidth: CGFloat = 540

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Mode").font(.headline)
                        if saved.themeChoice.mode == .auto {
                            Text(active == .light ? "Following macOS · Light" : "Following macOS · Dark")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Picker("Appearance mode", selection: $saved.themeChoice.mode) {
                        Text("Auto").tag(AppearanceMode.auto)
                        Text("Light").tag(AppearanceMode.light)
                        Text("Dark").tag(AppearanceMode.dark)
                    }
                    .labelsHidden().pickerStyle(.segmented).tint(selectionTint).frame(width: 184)
                    .accessibilityLabel("Appearance mode")
                }
                Divider()
                HStack(alignment: .firstTextBaseline) {
                    Text(name + " look").font(.title2.bold())
                    if slot != active {
                        Text("Saved for " + name.lowercased() + " mode").font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if Self.showsOtherLookLink(mode: saved.themeChoice.mode) {
                        Button(light ? "Edit dark look" : "Edit light look") {
                            let other: ColorScheme = light ? .dark : .light
                            editing = other == active ? nil : other
                        }
                        .buttonStyle(.link)
                    }
                }
                LookPreview(theme: theme, slot: slot, saved: saved)
                VStack(spacing: 0) {
                    HStack {
                        Text("Theme")
                        Spacer()
                        Button("\(theme.file.name) · Browse and Import…") {
                            pendingImport = nil
                            browsesThemes = true
                        }
                        .accessibilityLabel("Choose or import \(name.lowercased()) themes")
                        .accessibilityValue(theme.file.name)
                        .help("Browse, import and remove themes")
                    }
                    .padding(.vertical, 10)
                    Divider()
                    VStack(alignment: .leading, spacing: 7) {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text("Finish")
                            Text("Beta")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .accessibilityElement(children: .combine)
                        if theme.id == "classic-solid" {
                            Text("Gloss is opaque. Choose another theme to use a wallpaper.").font(.caption).foregroundStyle(.secondary)
                        } else {
                            Picker("Finish for both looks", selection: $saved.glassLevel) {
                                Text("Default").tag(GlassLevel?.none)
                                ForEach(GlassLevel.allCases, id: \.self) { Text($0.name).tag(Optional($0)) }
                            }
                            .pickerStyle(.segmented).tint(selectionTint).labelsHidden().accessibilityLabel("Finish for both looks")
                            .frame(maxWidth: .infinity)
                            Text(saved.glassLevel == nil ? "Both looks use their theme’s finish." : "Applies to light and dark looks.")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 10)
                    if let glass = saved.glass(for: theme, slot: slot) {
                        Divider()
                        wallpaperRow(glass).padding(.vertical, 10)
                    }
                }
                .padding(.horizontal, 14)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
                if let pictureError { Text(pictureError).foregroundStyle(.red) }
            }
            .frame(maxWidth: Self.maxContentWidth, alignment: .leading)
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .center)
        }
        .overlay { if isDropTarget { RoundedRectangle(cornerRadius: 12).strokeBorder(Color.accentColor, lineWidth: 2).allowsHitTesting(false) } }
        .dropDestination(for: URL.self) { urls, _ in
            guard !urls.isEmpty else { return false }
            themes.importDropped(urls) { items in
                pendingImport = ThemeImportBatch(items: items)
                browsesThemes = true
            }
            return true
        } isTargeted: { isDropTarget = $0 }
        .sheet(isPresented: $browsesThemes, onDismiss: { pendingImport = nil }) {
            ThemeBrowser(slot: slot, saved: $saved, themes: themes, initialImport: pendingImport)
        }
        .sheet(item: $crop) { selection in
            WallpaperCropEditor(selection: selection) { saved.setRailCrop($0, light: selection.setting.light) }
        }
        .onChange(of: saved.themeChoice.mode) { editing = nil }
        .onChange(of: active) { editing = nil }
        .onChange(of: slot) { pictureError = nil; browsesThemes = false }
    }

    private func wallpaperRow(_ setting: GlassSetting) -> some View {
        let picture = Wallpaper.picture(setting)
        let bundled = picture?.key.hasPrefix(Bundle.pulseResources.bundlePath + "/") == true
        let source = switch setting.wallpaper {
        case nil: bundled ? "Automatic · Pulse picture" : "Automatic · Desktop picture"
        case "pulse": "Pulse picture"
        default: bundled ? "Pulse picture · Custom file unavailable" : "Custom picture"
        }
        return HStack(spacing: 10) {
            if let image = picture?.image {
                Button {
                    let measured = railSize()
                    let vertical = (saved.dock ?? .right).isVertical
                    let fallback = vertical ? CGSize(width: 44, height: 94) : CGSize(width: 94, height: 44)
                    crop = CropSelection(image: image, setting: setting, theme: theme,
                                         rail: measured.width > 0 && measured.height > 0 ? measured : fallback)
                } label: {
                    VStack(spacing: 3) {
                        Image(decorative: image, scale: 1).resizable().scaledToFill()
                            .frame(width: 54, height: 36).clipShape(RoundedRectangle(cornerRadius: 6))
                        Text("Adjust crop…").font(.caption2)
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Adjust " + name.lowercased() + " wallpaper crop")
            }
            VStack(alignment: .leading, spacing: 2) {
                Text("Wallpaper")
                Text(picture == nil ? "Picture unavailable" : source).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Menu("Change…") {
                Button("Automatic") { setWallpaper(nil, light: setting.light) }
                Button("Pulse Picture") { setWallpaper("pulse", light: setting.light) }
                Divider()
                Button("Choose Picture…") {
                    // Let AppKit finish dismissing the menu before showing the picker.
                    DispatchQueue.main.async {
                        let panel = NSOpenPanel()
                        panel.allowedContentTypes = [.image]
                        NSApp.activate()
                        panel.begin { response in
                            guard response == .OK, let url = panel.url else { return }
                            MainActor.assumeIsolated {
                                do { setWallpaper(try Wallpaper.copyIn(url, light: setting.light), light: setting.light) }
                                catch { pictureError = error.localizedDescription }
                            }
                        }
                    }
                }
            }
            .fixedSize().accessibilityLabel("Change " + name.lowercased() + " wallpaper").accessibilityValue(source)
        }
    }

    private func setWallpaper(_ value: String?, light: Bool) {
        if light { saved.wallpaperLight = value } else { saved.wallpaperDark = value }
        pictureError = nil
    }
}

struct ThemeTrash: Sendable {
    let move: @Sendable (URL) throws -> Void
    static let system = ThemeTrash { try FileManager.default.trashItem(at: $0, resultingItemURL: nil) }
}

struct ThemeBrowser: View {
    let slot: ColorScheme
    @Binding var saved: AppState.Persisted
    @ObservedObject var themes: ThemeStore
    let trash: ThemeTrash

    @Environment(\.dismiss) private var dismiss
    @Environment(\.pulseSkin) private var skin
    @Environment(\.colorSchemeContrast) private var contrast
    @State private var selection: String
    @State private var importBatch: ThemeImportBatch?
    @State private var sessionOtherLookIDs: [String]
    @State private var actionMessage: String?
    @State private var warningExpanded: Bool
    @State private var folderIssuesExpanded: Bool
    @State private var showsCreate = false
    @State private var pendingRemoval: PulseTheme?
    @State private var isDropTarget = false
    @FocusState private var listFocused: Bool

    init(slot: ColorScheme, saved: Binding<AppState.Persisted>, themes: ThemeStore,
         initialImport: ThemeImportBatch? = nil, initialSelection: String? = nil,
         initialWarningExpanded: Bool = false, initialFolderIssuesExpanded: Bool = false,
         initialRemovalTarget: PulseTheme? = nil,
         trash: ThemeTrash = .system) {
        self.slot = slot
        self._saved = saved
        self.themes = themes
        self.trash = trash
        let preferred = initialSelection
            ?? initialImport?.preferredThemeID(for: slot)
            ?? themes.theme(for: slot, in: saved.wrappedValue.themeChoice).id
        var otherIDs: [String] = []
        for item in initialImport?.items ?? [] {
            if let id = item.themeID, let app = item.appearance, !app.fits(slot), !otherIDs.contains(id) {
                otherIDs.append(id)
            }
        }
        if let chosen = themes.themes.first(where: { $0.id == preferred }),
           !chosen.builtIn, !chosen.file.appearance.fits(slot), !otherIDs.contains(chosen.id) {
            otherIDs.append(chosen.id)
        }
        _selection = State(initialValue: preferred)
        _importBatch = State(initialValue: initialImport)
        _sessionOtherLookIDs = State(initialValue: otherIDs)
        _warningExpanded = State(initialValue: initialWarningExpanded)
        _folderIssuesExpanded = State(initialValue: initialFolderIssuesExpanded)
        _pendingRemoval = State(initialValue: initialRemovalTarget)
    }

    /// Imported rows visible in the list: every imported theme that fits `slot`, plus any opposite-look themes
    /// imported while this list is open so clicking away and back never loses them.
    static func visibleImported(from allThemes: [PulseTheme], slot: ColorScheme, sessionOtherLookIDs: [String]) -> [PulseTheme] {
        let sessionSet = Set(sessionOtherLookIDs)
        return allThemes.filter { !$0.builtIn && ($0.file.appearance.fits(slot) || sessionSet.contains($0.id)) }
    }

    static func showsFilename(for item: PulseTheme, in choices: [PulseTheme]) -> Bool {
        !item.builtIn && choices.filter { $0.file.name == item.file.name }.count > 1
    }

    static func rowAccessibilityLabel(for item: PulseTheme, in choices: [PulseTheme], current: String, hasWarning: Bool, slot: ColorScheme? = nil) -> String {
        let duplicate = choices.filter { $0.file.name == item.file.name }.count > 1
        var parts = [item.file.name]
        if duplicate {
            parts.append(item.builtIn ? "built into Pulse" : "\(item.id).json")
        }
        if !item.builtIn { parts.append("imported") }
        if let slot, !item.file.appearance.fits(slot) {
            parts.append(item.file.appearance == .light ? "for Light look" : "for Dark look")
        }
        if item.id == current { parts.append("in use") }
        if hasWarning { parts.append("contrast warning") }
        return parts.joined(separator: ", ")
    }

    static func otherLookExplanation(theme: PulseTheme, mode: AppearanceMode, isSaved: Bool) -> String {
        let targetName = theme.file.appearance == .light ? "Light" : "Dark"
        if isSaved {
            let when = mode == .auto
                ? "It will show whenever macOS uses \(targetName) appearance."
                : "It will show when you switch Mode to \(targetName) or Auto."
            return "Saved for \(targetName) look. \(when)"
        }
        let when = mode == .auto
            ? "whenever macOS uses \(targetName) appearance"
            : "when you switch Mode to \(targetName) or Auto"
        return "\(theme.file.name) is for \(targetName) look only. Click Use for \(targetName) Look to save it for \(when) (your Mode won't change)."
    }

    static func applyTheme(_ theme: PulseTheme, to targetSlot: ColorScheme, in choice: inout ThemeChoice) {
        if targetSlot == .light { choice.light = theme.id } else { choice.dark = theme.id }
        if ThemeStore.classicIDs.contains(theme.id) { choice.classic = theme.id }
    }

    var body: some View {
        let imported = Self.visibleImported(from: themes.themes, slot: slot, sessionOtherLookIDs: sessionOtherLookIDs)
        let builtIn = themes.choices(for: slot).filter(\.builtIn)
        let ordered = imported + builtIn
        let current = themes.theme(for: slot, in: saved.themeChoice).id
        let candidate = ordered.first { $0.id == selection }
            ?? themes.themes.first { $0.id == selection }
            ?? themes.theme(for: slot, in: saved.themeChoice)
        let fitsSlot = candidate.file.appearance.fits(slot)
        let targetSlot: ColorScheme = fitsSlot ? slot : (candidate.file.appearance == .light ? .light : .dark)
        let targetLookName = targetSlot == .light ? "Light" : "Dark"
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(slot == .light ? "Themes for Light look" : "Themes for Dark look").font(.title2.bold())
                Spacer()
                Button("Import…", action: importPanel)
                    .accessibilityLabel("Import theme files")
                Menu("More") {
                    Button("Export \(candidate.file.name)…") { export(candidate) }
                    if !candidate.builtIn {
                        Button("Show \(candidate.id).json in Finder") {
                            NSWorkspace.shared.activateFileViewerSelecting([themes.folder.appending(path: "\(candidate.id).json")])
                        }
                    } else {
                        Button("Open Themes Folder") { NSWorkspace.shared.open(themes.folder) }
                    }
                    Button("Create a Theme…") { showsCreate = true }
                    Button("Browse the Theme Collection") {
                        NSWorkspace.shared.open(URL(string: "https://github.com/tommyent/pulse/tree/main/themes")!)
                    }
                    Divider()
                    Button("Move to Trash…", role: .destructive) { beginRemove(candidate) }
                        .disabled(candidate.builtIn)
                }
                .fixedSize()
                .accessibilityLabel("More theme actions")
            }

            Divider()

            HStack(alignment: .top, spacing: 16) {
                ScrollViewReader { reader in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 2) {
                            if !imported.isEmpty {
                                Text("Imported")
                                    .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                                    .padding(.horizontal, 7).padding(.top, 2).padding(.bottom, 2)
                                    .accessibilityAddTraits(.isHeader)
                                ForEach(imported) { item in
                                    themeRow(item, in: ordered, current: current)
                                }
                            }
                            Text("Built into Pulse")
                                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                                .padding(.horizontal, 7).padding(.top, imported.isEmpty ? 2 : 8).padding(.bottom, 2)
                                .accessibilityAddTraits(.isHeader)
                            ForEach(builtIn) { item in
                                themeRow(item, in: ordered, current: current)
                            }
                        }
                        .padding(.vertical, 2)
                    }
                    .focusable()
                    .focused($listFocused)
                    .focusEffectDisabled()
                    .onKeyPress(keys: [.upArrow, .downArrow]) { press in
                        selection = ordered.moved(from: selection, by: press.key == .upArrow ? -1 : 1)
                        return .handled
                    }
                    .onAppear { reader.scrollTo(selection) }
                    .onChange(of: selection) { _, id in
                        warningExpanded = false
                        reader.scrollTo(id)
                    }
                }
                .frame(width: 168)

                Divider()

                VStack(alignment: .leading, spacing: 6) {
                    Text(candidate.file.name).font(.headline)
                    Text(candidate.builtIn ? "Built into Pulse" : "\(candidate.id).json")
                        .font(.caption).foregroundStyle(.secondary)
                    LookPreview(theme: candidate, slot: targetSlot, saved: saved)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(height: 178)

            feedbackSection(candidate: candidate, fitsSlot: fitsSlot)

            Divider()

            HStack {
                Text("Drop theme files here").font(.callout).foregroundStyle(.secondary)
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Use for \(targetLookName) Look") {
                    applyTheme(candidate, to: targetSlot)
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .accessibilityLabel("Use \(candidate.file.name) for \(targetLookName) Look")
            }
        }
        .padding(16)
        .frame(width: 618)
        .overlay {
            if isDropTarget {
                RoundedRectangle(cornerRadius: 10).strokeBorder(Color.accentColor, lineWidth: 2).allowsHitTesting(false)
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard !urls.isEmpty else { return false }
            handleDrop(urls)
            return true
        } isTargeted: { isDropTarget = $0 }
        .sheet(isPresented: $showsCreate) {
            CreateThemeSheet(folder: themes.folder)
        }
        .sheet(item: $pendingRemoval) { theme in
            let replacement = themes.replacementAfterRemoving(theme.id, in: saved.themeChoice)
            RemoveThemeConfirmation(theme: theme, choice: saved.themeChoice, replacement: replacement) {
                confirmRemove(theme, replacement: replacement)
            }
        }
        .onExitCommand { dismiss() }
    }

    private func themeRow(_ item: PulseTheme, in choices: [PulseTheme], current: String) -> some View {
        let chosen = item.id == selection
        let hasWarning = themes.warnings[item.id] != nil || themes.problems[item.id] != nil
        let showFile = Self.showsFilename(for: item, in: choices)
        let otherLookTag: String? = item.file.appearance.fits(slot) ? nil : (item.file.appearance == .light ? "Light look" : "Dark look")
        let subtitleParts = [showFile ? "\(item.id).json" : nil, otherLookTag].compactMap { $0 }
        let subtitle = subtitleParts.isEmpty ? nil : subtitleParts.joined(separator: " · ")
        let isCurrentForRow: Bool = {
            if item.file.appearance.fits(slot) { return item.id == current }
            let other = item.file.appearance == .light ? saved.themeChoice.light : saved.themeChoice.dark
            return item.id == other
        }()
        return Button {
            selection = item.id
            listFocused = true
        } label: {
            HStack(spacing: 6) {
                if !item.builtIn {
                    Image(systemName: "doc").font(.caption).foregroundStyle(chosen ? .primary : .secondary)
                        .accessibilityHidden(true)
                }
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.file.name).lineLimit(1)
                    if let subtitle {
                        Text(subtitle).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                if isCurrentForRow {
                    Image(systemName: "checkmark").font(.caption)
                        .accessibilityLabel(otherLookTag == nil ? "In use" : "Saved for \(otherLookTag!)")
                }
                if hasWarning {
                    Image(systemName: "exclamationmark.triangle").font(.caption)
                        .foregroundStyle(ThemeFileWarning.mark(on: skin).color)
                        .accessibilityLabel("Contrast warning")
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 7)
            .padding(.vertical, subtitle != nil ? 4 : 5)
            .background {
                if chosen {
                    RoundedRectangle(cornerRadius: 5)
                        .fill(Color.accentColor.opacity(contrast == .increased ? 0.45 : 0.33))
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .id(item.id)
        .accessibilityLabel(Self.rowAccessibilityLabel(for: item, in: choices, current: isCurrentForRow ? item.id : "", hasWarning: hasWarning, slot: slot))
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    static func folderIssuesHeadline(problemCount: Int, notice: String?) -> String? {
        if problemCount > 0 {
            let files = problemCount == 1 ? "1 file in the Themes folder can't be used" : "\(problemCount) files in the Themes folder can't be used"
            return notice == nil ? files : "\(files) · folder limit reached"
        }
        return notice == nil ? nil : "Some files in the Themes folder weren't loaded"
    }

    @ViewBuilder
    private func feedbackSection(candidate: PulseTheme, fitsSlot: Bool) -> some View {
        let warningText = themes.warnings[candidate.id]
        let problemText = themes.problems[candidate.id]
        let folderHeadline = Self.folderIssuesHeadline(problemCount: themes.problems.count, notice: themes.notice)
        let hasFeedback = !fitsSlot || warningText != nil || problemText != nil || folderHeadline != nil || importBatch != nil || actionMessage != nil
        if hasFeedback {
            let content = VStack(alignment: .leading, spacing: 6) {
                if !fitsSlot {
                    let otherSlot: ColorScheme = candidate.file.appearance == .light ? .light : .dark
                    let isSaved = (otherSlot == .light ? saved.themeChoice.light : saved.themeChoice.dark) == candidate.id
                    Text(Self.otherLookExplanation(theme: candidate, mode: saved.themeChoice.mode, isSaved: isSaved))
                        .font(.callout).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let warningText {
                    let headline = ThemeWarningSummary.headline(for: warningText)
                    VStack(alignment: .leading, spacing: 4) {
                        Button {
                            warningExpanded.toggle()
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: warningExpanded ? "chevron.down" : "chevron.right")
                                    .font(.caption.bold()).frame(width: 10).accessibilityHidden(true)
                                Text(headline).font(.callout)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Show contrast details: \(headline)")
                        .accessibilityValue(warningExpanded ? "Expanded" : "Collapsed")
                        if warningExpanded {
                            VStack(alignment: .leading, spacing: 3) {
                                ForEach(ThemeWarningSummary.lines(for: warningText), id: \.self) { line in
                                    Text(line).font(.caption).foregroundStyle(.secondary)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.leading, 15)
                        }
                    }
                }
                if let problemText {
                    let described = ThemeRejectionSummary.describe(problemText)
                    ThemeFileWarning(text: "\(candidate.id).json couldn't be reloaded: \(described.summary)")
                        .font(.caption)
                }
                if let batch = importBatch {
                    importBanner(batch)
                }
                if let folderHeadline {
                    VStack(alignment: .leading, spacing: 4) {
                        Button {
                            folderIssuesExpanded.toggle()
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: folderIssuesExpanded ? "chevron.down" : "chevron.right")
                                    .font(.caption.bold()).frame(width: 10).accessibilityHidden(true)
                                ThemeFileWarning(text: folderHeadline).font(.callout)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Show Themes folder problems: \(folderHeadline)")
                        .accessibilityValue(folderIssuesExpanded ? "Expanded" : "Collapsed")
                        if folderIssuesExpanded {
                            VStack(alignment: .leading, spacing: 4) {
                                ForEach(themes.problems.keys.sorted(), id: \.self) { id in
                                    let described = ThemeRejectionSummary.describe(themes.problems[id] ?? "")
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text("\(id).json — \(described.summary)").font(.caption)
                                            .fixedSize(horizontal: false, vertical: true)
                                        if let detail = described.detail {
                                            Text(detail).font(.caption2).foregroundStyle(.secondary)
                                                .fixedSize(horizontal: false, vertical: true)
                                        }
                                    }
                                }
                                if let notice = themes.notice {
                                    Text(notice).font(.caption).foregroundStyle(.secondary)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.leading, 15)
                        }
                    }
                }
                if let actionMessage {
                    Text(actionMessage).font(.callout).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            ViewThatFits(in: .vertical) {
                content
                ScrollView { content }
            }
            .frame(maxHeight: 74)
        }
    }

    @ViewBuilder
    private func importBanner(_ batch: ThemeImportBatch) -> some View {
        if let headline = batch.batchHeadline {
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(headline).font(.callout.weight(.medium))
                    Spacer()
                    if !batch.failed.isEmpty {
                        Button("Choose Another…", action: importPanel).controlSize(.small)
                    }
                }
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(batch.items) { item in
                        Text(Self.itemLine(item)).font(.caption).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        } else if let only = batch.items.first {
            switch only.outcome {
            case .added:
                EmptyView()
            case .existing(let id, _, _, _):
                Text("Already in your Themes folder — selected \(id).json.")
                    .font(.callout).foregroundStyle(.secondary)
            case .savedNotListed(let id, let name, let alreadyInFolder, let maxThemes):
                VStack(alignment: .leading, spacing: 2) {
                    Text(alreadyInFolder
                         ? "\(id).json is in your Themes folder, but Pulse shows at most \(maxThemes) imported themes"
                         : "\(name) was saved as \(id).json, but Pulse shows at most \(maxThemes) imported themes")
                        .font(.callout.weight(.medium))
                        .fixedSize(horizontal: false, vertical: true)
                    Text("Remove an unused imported theme or choose More › Open Themes Folder to make room.")
                        .font(.caption).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            case .failed(let reason):
                let described = ThemeRejectionSummary.describe(reason)
                HStack(alignment: .top, spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(only.fileName) couldn't be imported").font(.callout.weight(.medium))
                        Text(described.summary)
                            .font(.caption).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                        if let detail = described.detail {
                            Text(detail)
                                .font(.caption2).foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    Spacer()
                    Button("Choose Another…", action: importPanel).controlSize(.small)
                }
            }
        }
    }

    static func itemLine(_ item: ThemeImportItem) -> String {
        switch item.outcome {
        case .added(let id, let name, _, _):
            return "\(item.fileName): added \(name) as \(id).json"
        case .existing(let id, let name, _, _):
            return "\(item.fileName): already imported (\(name), \(id).json)"
        case .savedNotListed(let id, let name, let alreadyInFolder, let maxThemes):
            let whereText = alreadyInFolder ? "already in Themes folder as \(id).json" : "saved \(name) as \(id).json"
            return "\(item.fileName): \(whereText), but not listed (Pulse shows at most \(maxThemes) imported themes)"
        case .failed(let reason):
            let described = ThemeRejectionSummary.describe(reason)
            if let detail = described.detail {
                return "\(item.fileName): \(described.summary) (\(detail))"
            }
            return "\(item.fileName): \(described.summary)"
        }
    }

    private func importPanel() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = true
        panel.message = "Choose theme files to copy into Pulse's Themes folder"
        panel.begin { response in
            guard response == .OK, !panel.urls.isEmpty else { return }
            MainActor.assumeIsolated { handleImport(panel.urls) }
        }
    }

    private func recordImportResults(_ items: [ThemeImportItem]) {
        for item in items {
            if let id = item.themeID, let app = item.appearance, !app.fits(slot), !sessionOtherLookIDs.contains(id) {
                sessionOtherLookIDs.append(id)
            }
        }
        let batch = ThemeImportBatch(items: items)
        importBatch = batch
        if let target = batch.preferredThemeID(for: slot) {
            selection = target
        }
    }

    private func handleImport(_ urls: [URL]) {
        actionMessage = nil
        themes.importThemes(urls) { recordImportResults($0) }
    }

    private func handleDrop(_ urls: [URL]) {
        actionMessage = nil
        themes.importDropped(urls) { recordImportResults($0) }
    }

    private func applyTheme(_ theme: PulseTheme, to targetSlot: ColorScheme) {
        Self.applyTheme(theme, to: targetSlot, in: &saved.themeChoice)
        if targetSlot == slot {
            dismiss()
        }
    }
    private func export(_ theme: PulseTheme) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "\(theme.id).json"
        panel.begin { response in
            guard response == .OK, let url = panel.url else { return }
            let data = ThemeStore.file(theme.file), name = theme.file.name
            DispatchQueue.global(qos: .userInitiated).async {
                let result: String
                do {
                    try data.write(to: url, options: .atomic)
                    result = "Exported \(name) to \(url.lastPathComponent)."
                } catch {
                    result = "\(name) wasn't exported: \(error.localizedDescription)"
                }
                DispatchQueue.main.async { MainActor.assumeIsolated { actionMessage = result } }
            }
        }
    }

    private func beginRemove(_ theme: PulseTheme) {
        guard !theme.builtIn else { return }
        let inUse = saved.themeChoice.light == theme.id || saved.themeChoice.dark == theme.id
        if inUse {
            pendingRemoval = theme
        } else {
            let fallback = themes.theme(for: slot, in: saved.themeChoice).id
            themes.trashTheme(id: theme.id, trash: trash.move) { result in
                switch result {
                case .success:
                    importBatch = nil
                    selection = fallback
                    actionMessage = "Moved \(theme.id).json to Trash."
                case .failure(let problem):
                    actionMessage = "Couldn't move \(theme.id).json to Trash: \(problem.text)"
                }
            }
        }
    }

    private func confirmRemove(_ theme: PulseTheme, replacement: PulseTheme) {
        saved.themeChoice.replaceRemovedTheme(theme.id, with: replacement.id)
        pendingRemoval = nil
        themes.trashTheme(id: theme.id, trash: trash.move) { result in
            switch result {
            case .success:
                importBatch = nil
                selection = replacement.id
                actionMessage = "Moved \(theme.id).json to Trash. Now using \(replacement.file.name)."
            case .failure(let problem):
                actionMessage = "Couldn't move \(theme.id).json to Trash: \(problem.text)"
            }
        }
    }
}

struct RemoveThemeConfirmation: View {
    let theme: PulseTheme
    let choice: ThemeChoice
    let replacement: PulseTheme
    let confirm: () -> Void
    @Environment(\.dismiss) private var dismiss

    private var usedLooks: String {
        let inLight = choice.light == theme.id, inDark = choice.dark == theme.id
        if inLight && inDark { return "Light and Dark looks" }
        return inLight ? "Light look" : "Dark look"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Move “\(theme.file.name)” to Trash?").font(.headline)
            Text("“\(theme.file.name)” (\(theme.id).json) is currently used for your \(usedLooks). \(replacement.file.name) will take its place. You can restore the file from the Trash.")
                .font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Move to Trash", role: .destructive) {
                    confirm()
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .accessibilityLabel("Move \(theme.file.name) to Trash")
            }
        }
        .padding(20)
        .frame(width: 380)
    }
}

struct CreateThemeSheet: View {
    let folder: URL
    @Environment(\.dismiss) private var dismiss
    @State private var agentName = ""
    @State private var promptCopied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Create a theme").font(.headline)
            Text("The prompt directs your coding agent to the format guide in the Themes folder.")
                .font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                TextField("Theme name", text: $agentName, prompt: Text("Theme name (optional)"))
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                    .multilineTextAlignment(.leading)
                    .frame(width: 170)
                    .accessibilityLabel("Name for the agent's theme")
                    .onChange(of: agentName) { promptCopied = false }
                CopyPromptButton {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(ThemeStore.agentPrompt(folder: folder, name: agentName), forType: .string)
                    promptCopied = true
                }
                .help("Copies a line for a coding agent: read the guide in the Themes folder and save a theme there")
            }
            if promptCopied {
                Text("Paste the prompt into your coding agent.").font(.caption).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
            .padding(.top, 4)
        }
        .padding(20)
        .frame(width: 390)
    }
}

struct LookPreview: View {
    let theme: PulseTheme
    let slot: ColorScheme
    let saved: AppState.Persisted
    private static let sample = AccountSnapshot(id: .codex, displayName: "Codex", planLabel: "Sample",
        health: .ok, windows: [UsageWindow(id: "weekly", label: "Weekly", percentUsed: 7, resetsAt: Calendar.current.startOfDay(for: .now).addingTimeInterval(2 * 86400))],
        fetchedAt: .now, source: .mock)

    var body: some View {
        let vertical = (saved.dock ?? .right).isVertical
        let panels = vertical ? AnyLayout(HStackLayout(spacing: 3)) : AnyLayout(VStackLayout(spacing: 3))
        let rings = vertical ? AnyLayout(VStackLayout(spacing: 10)) : AnyLayout(HStackLayout(spacing: 10))
        return panels {
            rings {
                RingView(account: .codex, percent: 7, size: 28, showPercent: false)
                RingView(account: .claude, percent: 62, size: 28, showPercent: false)
            }
            .padding(8).pulseSurface(in: Capsule())
            UsageCard(snapshot: Self.sample, windows: Self.sample.windows, tailEdge: vertical ? .leading : .top,
                      tailAt: vertical ? 30 : nil)
        }
        .modifier(PanelLook(theme: theme, slot: slot, saved: saved))
        .environment(\.showsRemaining, saved.showRemaining ?? false)
        .environment(\.colorScheme, theme.file.scheme)
        .allowsHitTesting(false)
        .frame(maxWidth: .infinity, minHeight: 132)
        .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 12))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Rail and usage card preview")
        .accessibilityValue("Theme \(theme.file.name), Finish \(saved.glass(for: theme, slot: slot)?.level.name ?? "theme default")")
    }
}
