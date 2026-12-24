import Foundation

/// Runs Plannotator so that macOS counts it, and the Inbox server it leaves running, as its own and not Pulse's:
/// otherwise Vitals and Activity Monitor add the server's few hundred megabytes to Pulse. The checks compile this file.
enum InboxLaunch {
    /// Starts `exe` and, once it has exited, hands `done` its exit status on a background queue. False when it couldn't
    /// start.
    @discardableResult
    static func run(_ exe: URL, _ args: [String], environment: [String: String],
                    done: (@Sendable (Int32) -> Void)? = nil) -> Bool {
        guard let pid = spawn(exe, args, environment: environment) else { return false }
        DispatchQueue.global(qos: .utility).async {
            var raw: Int32 = 0
            while waitpid(pid, &raw, 0) == -1 && errno == EINTR {}
            done?(status(raw))
        }
        return true
    }

    /// posix_spawn rather than Process, which can't disclaim responsibility. The child gets /dev/null for stdin, stdout
    /// and stderr, default signals and only `environment`. Nil when it couldn't start.
    static func spawn(_ exe: URL, _ args: [String], environment: [String: String]) -> pid_t? {
        var actions: posix_spawn_file_actions_t?
        var attr: posix_spawnattr_t?
        guard posix_spawn_file_actions_init(&actions) == 0 else { return nil }
        defer { posix_spawn_file_actions_destroy(&actions) }
        guard posix_spawnattr_init(&attr) == 0 else { return nil }
        defer { posix_spawnattr_destroy(&attr) }
        var all = sigset_t(), none = sigset_t()
        sigfillset(&all); sigemptyset(&none)
        let setup = [
            posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0),
            posix_spawn_file_actions_addopen(&actions, 1, "/dev/null", O_WRONLY, 0),
            posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0),
            posix_spawnattr_setsigdefault(&attr, &all),   // Pulse's own ignored signals don't carry over
            posix_spawnattr_setsigmask(&attr, &none),
            posix_spawnattr_setflags(&attr, Int16(POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK)),
        ]
        guard setup.allSatisfy({ $0 == 0 }) else { return nil }
        // shortcut: private SPI, as Chromium and terminal apps use it; if a macOS drops it, the child counts as Pulse's
        // again (as with Process) and nothing else changes
        _ = disclaim?(&attr, 1)
        let argv = ([exe.path] + args).map { strdup($0) } + [nil]
        defer { argv.forEach { free($0) } }
        let envp = environment.map { strdup("\($0.key)=\($0.value)") } + [nil]
        defer { envp.forEach { free($0) } }
        guard argv.dropLast().allSatisfy({ $0 != nil }), envp.dropLast().allSatisfy({ $0 != nil }) else { return nil }
        var pid: pid_t = 0
        return posix_spawn(&pid, exe.path, &actions, &attr, argv, envp) == 0 ? pid : nil
    }

    /// What `Process.terminationStatus` gives for a raw wait status: the exit code, or the signal that ended it.
    static func status(_ raw: Int32) -> Int32 { (raw & 0x7f) == 0 ? (raw >> 8) & 0xff : raw & 0x7f }

    private typealias SetDisclaim = @convention(c) (UnsafeMutablePointer<posix_spawnattr_t?>, Int32) -> Int32
    private static let disclaim = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_spawnattrs_setdisclaim")
        .map { unsafeBitCast($0, to: SetDisclaim.self) }
}
