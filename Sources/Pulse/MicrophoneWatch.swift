import CoreAudio
import Foundation
#if canImport(PulseCore)
import PulseCore
#endif

/// Tracks continuous microphone use per audio process, including before a break or agent needs the call rule.
/// A list change retries missing process listeners, and an input change retries the list listener.
/// Each caller resamples when deciding whether to hold. The break clock checks every second while a break is due,
/// and the agents monitor checks every five seconds while an agent needs you.
@MainActor
final class MicrophoneWatch {
    static let shared = MicrophoneWatch()
    static let minimumDuration: TimeInterval = 10

    /// True only in the real app process when an app has been using the microphone continuously.
    /// Checks `flavor` before touching `shared` so preview/inert processes never start CoreAudio listeners.
    static func isCallActive(
        flavor: PulseFlavor = .current,
        check: (() -> Bool)? = nil
    ) -> Bool {
        guard PulseFlavor.current.isRealApp && flavor.isRealApp else { return false }
        return check?() ?? MicrophoneWatch.shared.callActive()
    }

    /// True only in the real app process when an app is recording input right now.
    /// Checks `flavor` before touching `shared` so preview/inert processes never start CoreAudio listeners.
    static func isAppRecording(
        flavor: PulseFlavor = .current,
        check: (() -> Bool)? = nil
    ) -> Bool {
        guard PulseFlavor.current.isRealApp && flavor.isRealApp else { return false }
        return check?() ?? MicrophoneWatch.shared.appRecording()
    }
    /// `listen` gives back what `stop` needs, or nil when the listener couldn't be added.
    struct Audio {
        var processes: () -> [AudioObjectID]
        var recordingApp: (AudioObjectID) -> Bool
        var listen: (AudioObjectID, AudioObjectPropertySelector, @escaping () -> Void) -> AudioObjectPropertyListenerBlock?
        var stop: (AudioObjectID, AudioObjectPropertySelector, @escaping AudioObjectPropertyListenerBlock) -> Void
    }

    nonisolated static let system = AudioObjectID(kAudioObjectSystemObject)
    private let audio: Audio
    private let uptime: () -> TimeInterval
    private var started: [AudioObjectID: TimeInterval] = [:]
    private var lastSample: TimeInterval = 0
    var changed: () -> Void
    private var listening: [AudioObjectID: AudioObjectPropertyListenerBlock] = [:]   // process → its input listener
    private var list: AudioObjectPropertyListenerBlock?

    /// The processes heard now (for the checks).
    var heard: Set<AudioObjectID> { Set(listening.keys) }
    /// Whether the process list itself is heard.
    var hearsList: Bool { list != nil }

    init(_ audio: Audio = .live, uptime: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
         changed: @escaping () -> Void = {}) {
        self.audio = audio
        self.uptime = uptime
        self.changed = changed
        listenToList()
        follow()
    }

    /// Recheck at the point of use as well, in case a listener couldn't be installed.
    func callActive() -> Bool {
        let now = uptime()
        sample(audio.processes(), now: now)
        return started.values.contains { now - $0 >= Self.minimumDuration }
    }

    /// Any eligible app input at the last check before a break covers the screen.
    func appRecording() -> Bool {
        sample(audio.processes(), now: uptime())
        return !started.isEmpty
    }

    private func sample(_ processes: some Sequence<AudioObjectID>, now: TimeInterval) {
        var recording: [AudioObjectID: TimeInterval] = [:]
        for process in processes where audio.recordingApp(process) {
            // Without a listener, samples a whole threshold apart could be two unrelated bursts.
            let observed = listening[process] != nil || now - lastSample < Self.minimumDuration
            recording[process] = observed ? started[process] ?? now : now
        }
        started = recording
        lastSample = now
    }

    private func listenToList() {
        guard list == nil else { return }
        list = audio.listen(Self.system, kAudioHardwarePropertyProcessObjectList) { [weak self] in self?.processesChanged() }
    }

    private func processesChanged() {
        follow()
        changed()   // a recording app may have just quit
    }

    private func inputChanged(_ process: AudioObjectID) {
        // A repeated notification during recording keeps the start time. An observed stop clears it.
        started[process] = audio.recordingApp(process) ? started[process] ?? uptime() : nil
        if list == nil {   // the list still unheard: try it again, and catch up on processes that came meanwhile
            listenToList()
            follow()
        }
        changed()
    }

    /// Listens to the processes there are now, and stops listening to the ones that are gone.
    private func follow() {
        let now = Set(audio.processes())
        for (process, block) in listening where !now.contains(process) {
            audio.stop(process, kAudioProcessPropertyIsRunningInput, block)
            listening[process] = nil
        }
        for process in now where listening[process] == nil {
            listening[process] = audio.listen(process, kAudioProcessPropertyIsRunningInput) { [weak self] in self?.inputChanged(process) }
            if listening[process] != nil { started[process] = nil }
        }
        sample(now, now: uptime())
    }
}

extension MicrophoneWatch.Audio {
    /// The real thing: listeners called on the main queue.
    static let live = MicrophoneWatch.Audio(
        processes: {
            var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyProcessObjectList,
                                                     mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
            var size: UInt32 = 0
            guard AudioObjectGetPropertyDataSize(MicrophoneWatch.system, &address, 0, nil, &size) == noErr else { return [] }
            var processes = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
            guard AudioObjectGetPropertyData(MicrophoneWatch.system, &address, 0, nil, &size, &processes) == noErr else { return [] }
            return Array(processes.prefix(Int(size) / MemoryLayout<AudioObjectID>.size))
        },
        recordingApp: { process in
            guard let running = uint32(process, kAudioProcessPropertyIsRunningInput), running != 0,
                  let rawPID = uint32(process, kAudioProcessPropertyPID), let pid = pid_t(exactly: rawPID), pid > 0
            else { return false }
            var path = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))   // PROC_PIDPATHINFO_MAXSIZE
            guard proc_pidpath(pid, &path, UInt32(path.count)) > 0 else { return false }
            return isCallClient(path: String(cString: path))
        },
        listen: { object, selector, call in
            var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                                     mElement: kAudioObjectPropertyElementMain)
            let block: AudioObjectPropertyListenerBlock = { _, _ in MainActor.assumeIsolated { call() } }
            return AudioObjectAddPropertyListenerBlock(object, &address, .main, block) == noErr ? block : nil
        },
        stop: { object, selector, block in
            var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                                     mElement: kAudioObjectPropertyElementMain)
            _ = AudioObjectRemovePropertyListenerBlock(object, &address, .main, block)   // a process that's gone took it along
        })

    private static func uint32(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector) -> UInt32? {
        var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var value: UInt32 = 0, size = UInt32(MemoryLayout<UInt32>.size)
        guard AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value) == noErr else { return nil }
        return value
    }

    static func isCallClient(path: String) -> Bool {
        // FaceTime and WebKit can delegate capture to a service outside the app bundle.
        if path == "/usr/libexec/avconferenced" || path.hasSuffix("/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU") { return true }
        return path.contains(".app/") && !path.contains("/System/Library/")
    }
}
