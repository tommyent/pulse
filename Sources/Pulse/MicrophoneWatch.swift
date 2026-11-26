import CoreAudio
import Foundation

/// Tells when an app may have started or stopped recording from a microphone: the property the call rule reads
/// (`BreakController.microphoneInUse`), each audio process's `kAudioProcessPropertyIsRunningInput`, heard on every
/// process, and the process list itself as processes come and go. A device running for output (music) doesn't change
/// it, so input starting or stopping on a device that's already playing is still heard. Only whether a process
/// records is heard, never what. A listener that can't be added is left out and tried again: a process's at the next
/// list change, the list's own at the next input change it hears. The agents ring's 5-second tick covers what's
/// missed meanwhile.
@MainActor
final class MicrophoneWatch {
    /// CoreAudio, or a check's stand-in: the processes, and adding or removing a listener on one object (`listen`
    /// gives back what `stop` needs, or nil when it couldn't be added).
    struct Audio {
        var processes: () -> [AudioObjectID]
        var listen: (AudioObjectID, AudioObjectPropertySelector, @escaping () -> Void) -> AudioObjectPropertyListenerBlock?
        var stop: (AudioObjectID, AudioObjectPropertySelector, @escaping AudioObjectPropertyListenerBlock) -> Void
    }

    nonisolated static let system = AudioObjectID(kAudioObjectSystemObject)
    private let audio: Audio
    private let changed: () -> Void
    private var listening: [AudioObjectID: AudioObjectPropertyListenerBlock] = [:]   // process → its input listener
    private var list: AudioObjectPropertyListenerBlock?

    /// The processes heard now (for the checks).
    var heard: Set<AudioObjectID> { Set(listening.keys) }
    /// Whether the process list itself is heard.
    var hearsList: Bool { list != nil }

    init(_ audio: Audio = .live, changed: @escaping () -> Void) {
        self.audio = audio
        self.changed = changed
        listenToList()
        follow()
    }

    private func listenToList() {
        guard list == nil else { return }
        list = audio.listen(Self.system, kAudioHardwarePropertyProcessObjectList) { [weak self] in self?.processesChanged() }
    }

    private func processesChanged() {
        follow()
        changed()   // a recording app may have just quit
    }

    private func inputChanged() {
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
            listening[process] = audio.listen(process, kAudioProcessPropertyIsRunningInput) { [weak self] in self?.inputChanged() }
        }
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
}
