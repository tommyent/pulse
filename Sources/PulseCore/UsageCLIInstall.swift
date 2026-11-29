import Foundation
import Darwin

/// Manages the symlink from `~/.local/bin/pulse` to the `pulse` CLI bundled inside `Pulse.app`.
/// Never overwrites or removes files that don't belong to Pulse.
public struct PulseCLIInstall: Equatable, Sendable {
    public static let binaryName = "pulse"
    public static let relativeBundlePath = "Contents/Helpers/pulse"
    public static let defaultInstallDirectory: URL = FileManager.default
        .homeDirectoryForCurrentUser.appending(path: ".local/bin")

    public let bundledURL: URL
    public let installURL: URL

    public init(bundledURL: URL, installURL: URL = defaultInstallDirectory.appending(path: binaryName)) {
        self.bundledURL = bundledURL
        self.installURL = installURL
    }

    /// Resolves the bundled CLI for the running Pulse build (`Contents/Helpers/pulse` inside `.app`,
    /// or sibling `PulseCLI` for bare SwiftPM dev builds).
    public static func current(bundleURL: URL = Bundle.main.bundleURL,
                               executableURL: URL? = Bundle.main.executableURL,
                               installDirectory: URL = defaultInstallDirectory) -> PulseCLIInstall {
        let installURL = installDirectory.appending(path: binaryName)
        let appHelper = bundleURL.appending(path: relativeBundlePath)
        if bundleURL.pathExtension == "app" || FileManager.default.isExecutableFile(atPath: appHelper.path) {
            return PulseCLIInstall(bundledURL: appHelper, installURL: installURL)
        }
        if let sibling = executableURL?.deletingLastPathComponent().appending(path: "PulseCLI"),
           FileManager.default.isExecutableFile(atPath: sibling.path) {
            return PulseCLIInstall(bundledURL: sibling, installURL: installURL)
        }
        return PulseCLIInstall(bundledURL: appHelper, installURL: installURL)
    }

    public enum Status: Equatable, Sendable {
        case bundledMissing
        case notInstalled
        case installed
        case linkedToOtherPulse(target: String, broken: Bool)
        case conflict(detail: String)
    }

    public enum InstallError: LocalizedError, Equatable {
        case bundledMissing(String)
        case conflict(String)
        case parentNotDirectory(String)
        case failed(String)

        public var errorDescription: String? {
            switch self {
            case .bundledMissing(let path): "Bundled command not found at \(path)."
            case .conflict(let detail): detail
            case .parentNotDirectory(let path): "\(path) exists and isn’t a folder."
            case .failed(let message): message
            }
        }
    }

    public var bundledExists: Bool {
        isExecutableRegularFile(at: bundledURL.path)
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
                return bundledExists ? .notInstalled : .bundledMissing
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
            return
        case .bundledMissing:
            throw InstallError.bundledMissing(Self.abbreviateHome(bundledURL.path))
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
        case .linkedToOtherPulse:
            let tmp = parent.appending(path: ".pulse-link-\(UUID().uuidString)")
            guard symlink(bundledURL.path, tmp.path) == 0 else {
                let err = errno
                throw InstallError.failed("Couldn’t create temporary link: \(String(cString: strerror(err))).")
            }
            defer { _ = unlink(tmp.path) }
            // Re-verify right before replacing so a concurrent swap cannot clobber a non-Pulse file.
            guard case .linkedToOtherPulse = status() else {
                if case .installed = status() { return }
                throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could update it.")
            }
            if rename(tmp.path, installURL.path) != 0 {
                let err = errno
                throw InstallError.failed("Couldn’t update link: \(String(cString: strerror(err))).")
            }
        }
    }

    /// Removes the symlink at `installURL` if and only if it belongs to Pulse.
    public func remove() throws {
        switch status() {
        case .notInstalled, .bundledMissing:
            return
        case .conflict(let detail):
            throw InstallError.conflict(detail)
        case .installed, .linkedToOtherPulse:
            var st = stat()
            guard lstat(installURL.path, &st) == 0, (st.st_mode & S_IFMT) == S_IFLNK else {
                throw InstallError.conflict("\(Self.abbreviateHome(installURL.path)) changed before Pulse could remove it.")
            }
            if unlink(installURL.path) != 0 {
                let err = errno
                if err == ENOENT { return }
                throw InstallError.failed("Couldn’t remove link: \(String(cString: strerror(err))).")
            }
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
        let candidate: URL
        if rawTarget.hasPrefix("/") {
            candidate = URL(fileURLWithPath: rawTarget)
        } else {
            candidate = baseDir.appending(path: rawTarget)
        }
        return canonicalPath(candidate.path)
    }

    private func canonicalPath(_ path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath().path
    }

    private func isPulseOwnedTarget(rawTarget: String, resolvedTarget: String, bundledCanonical: String) -> Bool {
        if resolvedTarget == bundledCanonical { return true }
        let suffix = "Pulse.app/\(Self.relativeBundlePath)"
        return rawTarget.hasSuffix(suffix) || resolvedTarget.hasSuffix(suffix)
    }
}
