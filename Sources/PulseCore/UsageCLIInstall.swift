import Foundation
import Darwin

/// Manages the symlink from `~/.local/bin/pulse` to the `pulse` CLI bundled inside `Pulse.app`.
/// Decides ownership by verifying the target's enclosing app bundle has `CFBundleIdentifier == io.github.tommyent.pulse`
/// (or matches the exact target Pulse previously linked, so moving Pulse still shows a broken link that can be updated).
/// Never overwrites or removes files or links that don't belong to Pulse.
public struct PulseCLIInstall: Sendable {
    public static let binaryName = "pulse"
    public static let relativeBundlePath = "Contents/Helpers/pulse"
    public static let defaultInstallDirectory: URL = FileManager.default
        .homeDirectoryForCurrentUser.appending(path: ".local/bin")
    public static let defaultRecordURL: URL = PulseStorage.directory.appending(path: "cli-link")

    public let bundledURL: URL
    public let installURL: URL
    public let recordURL: URL
    private let transientCheck: @Sendable (URL) -> Bool

    public init(
        bundledURL: URL,
        installURL: URL = defaultInstallDirectory.appending(path: binaryName),
        recordURL: URL = defaultRecordURL,
        isTransientLocation: (@Sendable (URL) -> Bool)? = nil
    ) {
        self.bundledURL = bundledURL
        self.installURL = installURL
        self.recordURL = recordURL
        self.transientCheck = isTransientLocation ?? { Self.defaultIsTransientLocation($0) }
    }

    /// Resolves the bundled CLI for the running Pulse build (`Contents/Helpers/pulse` inside `.app`,
    /// or sibling `PulseCLI` for bare SwiftPM dev builds).
    public static func current(bundleURL: URL = Bundle.main.bundleURL,
                               executableURL: URL? = Bundle.main.executableURL,
                               installDirectory: URL = defaultInstallDirectory,
                               recordURL: URL = defaultRecordURL) -> PulseCLIInstall {
        let installURL = installDirectory.appending(path: binaryName)
        let appHelper = bundleURL.appending(path: relativeBundlePath)
        if bundleURL.pathExtension == "app" || FileManager.default.isExecutableFile(atPath: appHelper.path) {
            return PulseCLIInstall(bundledURL: appHelper, installURL: installURL, recordURL: recordURL)
        }
        if let sibling = executableURL?.deletingLastPathComponent().appending(path: "PulseCLI"),
           FileManager.default.isExecutableFile(atPath: sibling.path) {
            return PulseCLIInstall(bundledURL: sibling, installURL: installURL, recordURL: recordURL)
        }
        return PulseCLIInstall(bundledURL: appHelper, installURL: installURL, recordURL: recordURL)
    }

    public enum Status: Equatable, Sendable {
        case bundledMissing
        case transientLocation
        case notInstalled
        case installed
        case linkedToOtherPulse(target: String, broken: Bool)
        case conflict(detail: String)
    }

    public enum InstallError: LocalizedError, Equatable {
        case bundledMissing(String)
        case transientLocation(String)
        case conflict(String)
        case parentNotDirectory(String)
        case failed(String)

        public var errorDescription: String? {
            switch self {
            case .bundledMissing(let path): "Bundled command not found at \(path)."
            case .transientLocation(let message): message
            case .conflict(let detail): detail
            case .parentNotDirectory(let path): "\(path) exists and isn’t a folder."
            case .failed(let message): message
            }
        }
    }

    public static let moveToApplicationsMessage = "Move Pulse to Applications, then install."

    public var bundledExists: Bool {
        isExecutableRegularFile(at: bundledURL.path)
    }

    public var isTransient: Bool {
        transientCheck(bundledURL)
    }

    public var canInstall: Bool {
        bundledExists && !isTransient
    }

    /// True when the bundle runs translocated, from a read-only volume, or from a mounted disk image.
    public static func defaultIsTransientLocation(_ url: URL) -> Bool {
        let raw = url.path
        let resolved = URL(fileURLWithPath: raw).standardizedFileURL.resolvingSymlinksInPath().path
        if raw.contains("/AppTranslocation/") || resolved.contains("/AppTranslocation/") {
            return true
        }
        var probe = URL(fileURLWithPath: resolved)
        while !FileManager.default.fileExists(atPath: probe.path), probe.path != "/" {
            probe = probe.deletingLastPathComponent()
        }
        var sfs = statfs()
        if statfs(probe.path, &sfs) == 0, (sfs.f_flags & UInt32(MNT_RDONLY)) != 0 {
            return true
        }
        if let values = try? probe.resourceValues(forKeys: [.volumeIsReadOnlyKey, .volumeIsEjectableKey]),
           values.volumeIsReadOnly == true || values.volumeIsEjectable == true {
            return true
        }
        return false
    }

    private func isExecutableRegularFile(at path: String) -> Bool {
        var st = stat()
        guard stat(path, &st) == 0, (st.st_mode & S_IFMT) == S_IFREG else { return false }
        return access(path, X_OK) == 0
    }

    public func status() -> Status {
        var st = stat()
        if lstat(installURL.path, &st) != 0 {
            let err = errno
            if err == ENOENT {
                if !bundledExists { return .bundledMissing }
                if isTransient { return .transientLocation }
                return .notInstalled
            }
            if err == ENOTDIR {
                return .conflict(detail: "\(Self.abbreviateHome(installURL.deletingLastPathComponent().path)) exists and isn’t a folder.")
            }
            return .conflict(detail: "Couldn’t inspect \(Self.abbreviateHome(installURL.path)): \(String(cString: strerror(err))).")
        }

        let linkDisplay = Self.abbreviateHome(installURL.path)
        guard (st.st_mode & S_IFMT) == S_IFLNK else {
            let kind = (st.st_mode & S_IFMT) == S_IFDIR ? "a folder" : "a file"
            return .conflict(detail: "\(linkDisplay) is already \(kind) that Pulse didn’t create.")
        }

        guard let rawTarget = readSymlink(at: installURL.path) else {
            return .conflict(detail: "Couldn’t read link at \(linkDisplay).")
        }

        let resolvedTarget = resolveTarget(rawTarget, relativeTo: installURL.deletingLastPathComponent())
        let bundledCanonical = canonicalPath(bundledURL.path)

        if bundledExists, resolvedTarget == bundledCanonical {
            return .installed
        }
        if isPulseOwnedTarget(rawTarget: rawTarget, resolvedTarget: resolvedTarget, bundledCanonical: bundledCanonical) {
            let broken = !isExecutableRegularFile(at: installURL.path)
            return .linkedToOtherPulse(target: rawTarget, broken: broken)
        }
        return .conflict(detail: "\(linkDisplay) points to \(Self.abbreviateHome(rawTarget)), not Pulse.")
    }

    /// Creates or atomically updates the symlink at `installURL`. Never overwrites non-Pulse files.
    public func install() throws {
        guard bundledExists else {
            throw InstallError.bundledMissing(Self.abbreviateHome(bundledURL.path))
        }
        guard !isTransient else {
            throw InstallError.transientLocation(Self.moveToApplicationsMessage)
        }
        let parent = installURL.deletingLastPathComponent()
        var parentStat = stat()
        if stat(parent.path, &parentStat) == 0 {
            guard (parentStat.st_mode & S_IFMT) == S_IFDIR else {
                throw InstallError.parentNotDirectory(Self.abbreviateHome(parent.path))
            }
        } else {
            do {
                try FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
            } catch {
                throw InstallError.failed("Couldn’t create \(Self.abbreviateHome(parent.path)): \(error.localizedDescription)")
            }
        }

        switch status() {
        case .installed:
            saveRecord(bundledURL.path)
            return
        case .bundledMissing:
            throw InstallError.bundledMissing(Self.abbreviateHome(bundledURL.path))
        case .transientLocation:
            throw InstallError.transientLocation(Self.moveToApplicationsMessage)
        case .conflict(let detail):
            throw InstallError.conflict(detail)
        case .notInstalled:
            if symlink(bundledURL.path, installURL.path) != 0 {
                let err = errno
                if err == EEXIST {
                    throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) already exists.")
                }
                throw InstallError.failed("Couldn’t create link: \(String(cString: strerror(err))).")
            }
            saveRecord(bundledURL.path)
        case .linkedToOtherPulse:
            let tmp = parent.appending(path: ".pulse-link-\(UUID().uuidString)")
            guard symlink(bundledURL.path, tmp.path) == 0 else {
                let err = errno
                throw InstallError.failed("Couldn’t create temporary link: \(String(cString: strerror(err))).")
            }
            defer { _ = unlink(tmp.path) }
            // shortcut: a concurrent swap in ~/.local/bin between this re-check and rename is still possible.
            guard case .linkedToOtherPulse = status() else {
                if case .installed = status() {
                    saveRecord(bundledURL.path)
                    return
                }
                throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could update it.")
            }
            if rename(tmp.path, installURL.path) != 0 {
                let err = errno
                throw InstallError.failed("Couldn’t update link: \(String(cString: strerror(err))).")
            }
            saveRecord(bundledURL.path)
        }
    }

    /// Removes the symlink at `installURL` if and only if it belongs to Pulse.
    public func remove() throws {
        switch status() {
        case .notInstalled, .bundledMissing, .transientLocation:
            clearRecord()
            return
        case .conflict(let detail):
            throw InstallError.conflict(detail)
        case .installed, .linkedToOtherPulse:
            // shortcut: a concurrent swap in ~/.local/bin between this re-check and unlink is still possible.
            let fresh = status()
            guard fresh == .installed || { if case .linkedToOtherPulse = fresh { return true }; return false }() else {
                throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could remove it.")
            }
            if unlink(installURL.path) != 0 {
                let err = errno
                if err == ENOENT {
                    clearRecord()
                    return
                }
                throw InstallError.failed("Couldn’t remove link: \(String(cString: strerror(err))).")
            }
            clearRecord()
        }
    }

    public static func abbreviateHome(_ path: String, home: String = FileManager.default.homeDirectoryForCurrentUser.path) -> String {
        if path == home { return "~" }
        let prefix = home.hasSuffix("/") ? home : home + "/"
        if path.hasPrefix(prefix) { return "~/" + path.dropFirst(prefix.count) }
        return path
    }

    private func readSymlink(at path: String) -> String? {
        try? FileManager.default.destinationOfSymbolicLink(atPath: path)
    }

    private func resolveTarget(_ rawTarget: String, relativeTo baseDir: URL) -> String {
        let candidate = rawTarget.hasPrefix("/") ? URL(fileURLWithPath: rawTarget) : baseDir.appending(path: rawTarget)
        return canonicalPath(candidate.path)
    }

    private func canonicalPath(_ path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath().path
    }

    private func isPulseOwnedTarget(rawTarget: String, resolvedTarget: String, bundledCanonical: String) -> Bool {
        if bundledExists, resolvedTarget == bundledCanonical { return true }
        if isHelperInsidePulseBundle(resolvedTarget) { return true }
        // Only for a dangling link (e.g. Pulse moved after creating it): match the exact target Pulse recorded.
        if !FileManager.default.fileExists(atPath: resolvedTarget), let recorded = readRecord() {
            if recorded == rawTarget || canonicalPath(recorded) == resolvedTarget {
                return true
            }
        }
        return false
    }

    /// True iff `path` is `<bundle>/Contents/Helpers/pulse` and `<bundle>/Contents/Info.plist`
    /// declares `CFBundleIdentifier == io.github.tommyent.pulse`.
    private func isHelperInsidePulseBundle(_ path: String) -> Bool {
        let targetURL = URL(fileURLWithPath: path).standardizedFileURL
        guard targetURL.lastPathComponent == Self.binaryName else { return false }
        let helpersDir = targetURL.deletingLastPathComponent()
        guard helpersDir.lastPathComponent == "Helpers" else { return false }
        let contentsDir = helpersDir.deletingLastPathComponent()
        guard contentsDir.lastPathComponent == "Contents" else { return false }
        let plistURL = contentsDir.appending(path: "Info.plist")
        guard let data = try? Data(contentsOf: plistURL),
              let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
              let bundleID = plist["CFBundleIdentifier"] as? String else {
            return false
        }
        return bundleID == PulseStorage.bundleIdentifier
    }

    private func readRecord() -> String? {
        guard let raw = try? String(contentsOf: recordURL, encoding: .utf8) else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func saveRecord(_ target: String) {
        let dir = recordURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? Data((target + "\n").utf8).write(to: recordURL, options: .atomic)
    }

    private func clearRecord() {
        try? FileManager.default.removeItem(at: recordURL)
    }
}
