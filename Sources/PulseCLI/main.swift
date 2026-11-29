import AppKit
import Foundation
import MachO
#if canImport(PulseCore)
import PulseCore
#endif

private func runningPulse() -> (running: Bool, launchedAt: Date?) {
    let apps = NSRunningApplication
        .runningApplications(withBundleIdentifier: PulseStorage.bundleIdentifier)
        .filter { !$0.isTerminated }
    guard !apps.isEmpty else { return (false, nil) }
    return (true, apps.compactMap(\.launchDate).max())
}

private func executableURL() -> URL? {
    var size: UInt32 = 0
    _ = _NSGetExecutablePath(nil, &size)
    guard size > 0 else { return nil }
    var buffer = [CChar](repeating: 0, count: Int(size))
    guard _NSGetExecutablePath(&buffer, &size) == 0 else { return nil }
    return URL(fileURLWithPath: String(cString: buffer)).resolvingSymlinksInPath()
}

private func cliVersion() -> String {
    guard let exe = executableURL() else { return "pulse (development build)" }
    // Inside Pulse.app/Contents/Helpers/pulse, Info.plist sits at ../../Info.plist.
    let plistURL = exe.deletingLastPathComponent().deletingLastPathComponent().appending(path: "Info.plist")
    if let data = try? Data(contentsOf: plistURL),
       let info = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
       let short = info["CFBundleShortVersionString"] as? String {
        let build = info["CFBundleVersion"] as? String
        let commit = info["PulseCommit"] as? String
        let detail = [build, commit].compactMap { $0 }.joined(separator: ", ")
        return detail.isEmpty ? "pulse \(short)" : "pulse \(short) (\(detail))"
    }
    return "pulse (development build)"
}

let pulseState = runningPulse()
let result = UsageCommand.run(
    arguments: Array(CommandLine.arguments.dropFirst()),
    pulseRunning: { pulseState.running },
    pulseLaunchedAt: { pulseState.launchedAt },
    version: cliVersion()
)
if !result.stdout.isEmpty {
    FileHandle.standardOutput.write(Data(result.stdout.utf8))
}
if !result.stderr.isEmpty {
    FileHandle.standardError.write(Data(result.stderr.utf8))
}
exit(result.exitCode)
