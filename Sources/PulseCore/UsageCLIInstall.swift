import Foundation
import Darwin

/// Manages the symlink from `~/.local/bin/pulse` to the `pulse` CLI bundled inside `Pulse.app`.
/// Decides ownership by verifying the target's enclosing app bundle has `CFBundleIdentifier == io.github.tommyent.pulse`
/// (or, for a dangling link after Pulse moved, matching the exact target Pulse recorded).
/// Uses atomic `RENAME_SWAP` / rename-aside (`RENAME_EXCL`) so a concurrent entry at `~/.local/bin/pulse`
/// is never overwritten or deleted.
public struct PulseCLIInstall: Sendable {
    public static let binaryName = "pulse"
    public static let relativeBundlePath = "Contents/Helpers/pulse"
    public static let defaultInstallDirectory: URL = FileManager.default
        .homeDirectoryForCurrentUser.appending(path: ".local/bin")
    public static let defaultRecordURL: URL = PulseStorage.directory.appending(path: "cli-link")

    /// Optional hooks for deterministic offline race tests (all nil in production).
    public struct Hooks: Sendable {
        public var beforeSwap: (@Sendable () -> Void)?
        public var beforeRemoveAside: (@Sendable () -> Void)?
        public var beforeRemoveRestore: (@Sendable () -> Void)?

        public init(
            beforeSwap: (@Sendable () -> Void)? = nil,
            beforeRemoveAside: (@Sendable () -> Void)? = nil,
            beforeRemoveRestore: (@Sendable () -> Void)? = nil
        ) {
            self.beforeSwap = beforeSwap
            self.beforeRemoveAside = beforeRemoveAside
            self.beforeRemoveRestore = beforeRemoveRestore
        }
    }

    public let bundledURL: URL
    public let installURL: URL
    public let recordURL: URL
    private let transientCheck: @Sendable (URL) -> Bool
    private let hooks: Hooks

    public init(
        bundledURL: URL,
        installURL: URL = defaultInstallDirectory.appending(path: binaryName),
        recordURL: URL = defaultRecordURL,
        isTransientLocation: (@Sendable (URL) -> Bool)? = nil,
        hooks: Hooks = Hooks()
    ) {
        self.bundledURL = bundledURL
        self.installURL = installURL
        self.recordURL = recordURL
        self.transientCheck = isTransientLocation ?? { Self.defaultIsTransientLocation($0) }
        self.hooks = hooks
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
            try updateLinkAtomically(in: parent)
        }
    }

    /// Swaps a fresh temporary symlink into `installURL` via `RENAME_SWAP`, then inspects the swapped-out
    /// entry at the private temporary path. Unlinks it only if it belonged to Pulse; otherwise swaps it back.
    private func updateLinkAtomically(in parent: URL) throws {
        let tmp = parent.appending(path: ".pulse-link-\(UUID().uuidString)")
        guard symlink(bundledURL.path, tmp.path) == 0 else {
            let err = errno
            throw InstallError.failed("Couldn’t create temporary link: \(String(cString: strerror(err))).")
        }
        var cleanupTmp = true
        defer { if cleanupTmp { _ = unlink(tmp.path) } }

        hooks.beforeSwap?()

        if renamex_np(tmp.path, installURL.path, UInt32(RENAME_SWAP)) != 0 {
            let err = errno
            if err == ENOENT {
                // Old link disappeared before the swap; move into place only if still vacant.
                if renamex_np(tmp.path, installURL.path, UInt32(RENAME_EXCL)) == 0 {
                    cleanupTmp = false
                    saveRecord(bundledURL.path)
                    return
                }
                let exclErr = errno
                if exclErr == EEXIST {
                    throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could update it.")
                }
                throw InstallError.failed("Couldn’t update link: \(String(cString: strerror(exclErr))).")
            }
            throw InstallError.failed("Couldn’t update link: \(String(cString: strerror(err))).")
        }

        // installURL now points to our new helper, and tmp holds whatever previously lived at installURL.
        if isPulseOwnedEntry(at: tmp.path, relativeTo: parent) {
            _ = unlink(tmp.path)
            cleanupTmp = false
            saveRecord(bundledURL.path)
            return
        }

        // Foreign entry was swapped out: swap it straight back to installURL.
        if renamex_np(tmp.path, installURL.path, UInt32(RENAME_SWAP)) == 0 {
            // Only unlink tmp if our own temporary link came back to tmp (guard against a third concurrent writer).
            if isSymlink(at: tmp.path, rawTarget: bundledURL.path) {
                _ = unlink(tmp.path)
                cleanupTmp = false
                throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could update it.")
            }
            cleanupTmp = false
            throw InstallError.conflict(
                "\(Self.abbreviateHome(installURL.path)) changed during update; an unexpected entry was preserved at \(Self.abbreviateHome(tmp.path))."
            )
        }

        let swapBackErr = errno
        if swapBackErr == ENOENT, renamex_np(tmp.path, installURL.path, UInt32(RENAME_EXCL)) == 0 {
            cleanupTmp = false
            throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could update it.")
        }

        // Never destroy the foreign entry at tmp; leave it intact and tell the user where it is.
        cleanupTmp = false
        throw InstallError.conflict(
            "\(Self.abbreviateHome(installURL.path)) changed during update and couldn’t be restored; the previous entry was left at \(Self.abbreviateHome(tmp.path))."
        )
    }

    /// Removes the symlink at `installURL` if and only if it belongs to Pulse.
    /// Atomically renames the entry aside first, verifies ownership at the private name, and either unlinks
    /// it or renames it back with `RENAME_EXCL` so a foreign entry is never overwritten or deleted.
    public func remove() throws {
        switch status() {
        case .notInstalled, .bundledMissing, .transientLocation:
            clearRecord()
            return
        case .conflict(let detail):
            throw InstallError.conflict(detail)
        case .installed, .linkedToOtherPulse:
            let parent = installURL.deletingLastPathComponent()
            let tmp = parent.appending(path: ".pulse-remove-\(UUID().uuidString)")

            hooks.beforeRemoveAside?()

            if renamex_np(installURL.path, tmp.path, UInt32(RENAME_EXCL)) != 0 {
                let err = errno
                if err == ENOENT {
                    clearRecord()
                    return
                }
                throw InstallError.failed("Couldn’t inspect link for removal: \(String(cString: strerror(err))).")
            }

            if isPulseOwnedEntry(at: tmp.path, relativeTo: parent) {
                if unlink(tmp.path) != 0 {
                    let err = errno
                    if err != ENOENT {
                        throw InstallError.failed("Couldn’t remove link: \(String(cString: strerror(err))).")
                    }
                }
                clearRecord()
                return
            }

            // Foreign entry: restore without overwriting anything that appeared at installURL meanwhile.
            hooks.beforeRemoveRestore?()
            if renamex_np(tmp.path, installURL.path, UInt32(RENAME_EXCL)) == 0 {
                throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could remove it.")
            }
            throw InstallError.conflict(
                "\(Self.abbreviateHome(installURL.path)) changed before Pulse could remove it and another entry took its place; the displaced entry was left at \(Self.abbreviateHome(tmp.path))."
            )
        }
    }

    public static func abbreviateHome(_ path: String, home: String = FileManager.default.homeDirectoryForCurrentUser.path) -> String {
        if path == home { return "~" }
        let prefix = home.hasSuffix("/") ? home : home + "/"
        if path.hasPrefix(prefix) { return "~/" + path.dropFirst(prefix.count) }
        return path
    }

    private func isSymlink(at path: String, rawTarget expected: String) -> Bool {
        var st = stat()
        guard lstat(path, &st) == 0, (st.st_mode & S_IFMT) == S_IFLNK else { return false }
        return readSymlink(at: path) == expected
    }

    private func isPulseOwnedEntry(at entryPath: String, relativeTo baseDir: URL) -> Bool {
        var st = stat()
        guard lstat(entryPath, &st) == 0, (st.st_mode & S_IFMT) == S_IFLNK else { return false }
        guard let rawTarget = readSymlink(at: entryPath) else { return false }
        let resolvedTarget = resolveTarget(rawTarget, relativeTo: baseDir)
        let bundledCanonical = canonicalPath(bundledURL.path)
        return isPulseOwnedTarget(rawTarget: rawTarget, resolvedTarget: resolvedTarget, bundledCanonical: bundledCanonical)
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
        let fd = open(recordURL.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
        guard fd >= 0 else { return nil }
        defer { _ = Darwin.close(fd) }
        var st = stat()
        guard fstat(fd, &st) == 0, (st.st_mode & S_IFMT) == S_IFREG, st.st_size > 0, st.st_size <= 16_384 else {
            return nil
        }
        var buffer = [UInt8](repeating: 0, count: Int(st.st_size))
        let count = buffer.withUnsafeMutableBytes { ptr in
            ptr.baseAddress.map { Darwin.read(fd, $0, ptr.count) } ?? -1
        }
        guard count > 0 else { return nil }
        let trimmed = String(decoding: buffer.prefix(count), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// Writes `recordURL` only if it is absent or already a regular file; leaves directories, symlinks and
    /// any other non-regular entries untouched.
    private func saveRecord(_ target: String) {
        let dir = recordURL.deletingLastPathComponent()
        var dirStat = stat()
        if stat(dir.path, &dirStat) == 0 {
            guard (dirStat.st_mode & S_IFMT) == S_IFDIR else { return }
        } else {
            guard (try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)) != nil else { return }
        }

        var existing = stat()
        let exists: Bool
        if lstat(recordURL.path, &existing) == 0 {
            guard (existing.st_mode & S_IFMT) == S_IFREG else { return }
            exists = true
        } else if errno == ENOENT {
            exists = false
        } else {
            return
        }

        let tmp = dir.appending(path: ".cli-link-\(UUID().uuidString)")
        let fd = open(tmp.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard fd >= 0 else { return }
        let bytes = Array((target + "\n").utf8)
        let wrote = bytes.withUnsafeBytes { ptr in
            ptr.baseAddress.map { Darwin.write(fd, $0, ptr.count) == ptr.count } ?? false
        }
        _ = Darwin.close(fd)
        guard wrote else {
            _ = unlink(tmp.path)
            return
        }

        if !exists {
            if renamex_np(tmp.path, recordURL.path, UInt32(RENAME_EXCL)) != 0 {
                _ = unlink(tmp.path)
            }
            return
        }

        if renamex_np(tmp.path, recordURL.path, UInt32(RENAME_SWAP)) != 0 {
            if errno == ENOENT, renamex_np(tmp.path, recordURL.path, UInt32(RENAME_EXCL)) == 0 {
                return
            }
            _ = unlink(tmp.path)
            return
        }
        var swapped = stat()
        if lstat(tmp.path, &swapped) == 0, (swapped.st_mode & S_IFMT) == S_IFREG {
            _ = unlink(tmp.path)
        } else if renamex_np(tmp.path, recordURL.path, UInt32(RENAME_SWAP)) == 0 {
            var back = stat()
            if lstat(tmp.path, &back) == 0, (back.st_mode & S_IFMT) == S_IFREG {
                _ = unlink(tmp.path)
            }
        }
    }

    /// Removes `recordURL` only if it is a regular file, via rename-aside and plain `unlink` (never recursive).
    private func clearRecord() {
        var st = stat()
        guard lstat(recordURL.path, &st) == 0, (st.st_mode & S_IFMT) == S_IFREG else { return }
        let dir = recordURL.deletingLastPathComponent()
        let tmp = dir.appending(path: ".cli-link-rm-\(UUID().uuidString)")
        guard renamex_np(recordURL.path, tmp.path, UInt32(RENAME_EXCL)) == 0 else { return }
        var moved = stat()
        if lstat(tmp.path, &moved) == 0, (moved.st_mode & S_IFMT) == S_IFREG {
            _ = unlink(tmp.path)
        } else {
            _ = renamex_np(tmp.path, recordURL.path, UInt32(RENAME_EXCL))
        }
    }
}
