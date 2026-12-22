//! Feeds `pulse_core::signals` from Windows: the lock and sleep from messages to a hidden window, the microphone from
//! Core Audio's session events, and the idle time read when someone asks. The rules are in the core, with their tests.

use pulse_core::signals::{MicrophoneTracker, Session, Signals, can_be_call, filetime, idle_from_ticks};
use std::collections::HashMap;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, PROPERTYKEY, WPARAM};
use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE,
    DEVICE_STATE_ACTIVE, EDataFlow, ERole, IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents,
    IAudioSessionEvents_Impl, IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::Power::RegisterSuspendResumeNotification;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEX_LEVEL1_W, WTSINFOEXW,
    WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
};
use windows::Win32::System::SystemInformation::{GetSystemWindowsDirectoryW, GetTickCount};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE,
    KillTimer, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, RegisterClassW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_POWERBROADCAST, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};
use windows::core::{BOOL, GUID, Interface, PCWSTR, PWSTR, Ref, Result, implement, w};

/// Starts both watchers, for as long as Pulse runs. Call it once.
pub fn start_signals(signals: &Signals) {
    signals.read_idle_with(idle);
    let (for_session, for_microphone) = (signals.clone(), signals.clone());
    // Without a thread the signal keeps its quiet value: not locked, nobody recording.
    let _ = std::thread::Builder::new().name("pulse-session".into()).spawn(move || watch_session(for_session));
    let _ =
        std::thread::Builder::new().name("pulse-microphone".into()).spawn(move || watch_microphone(&for_microphone));
}

/// When this person signed in to Windows. Between Pulse's last save and a later sign-in nobody was at the PC. It is
/// used rather than the time Windows booted, because a shutdown with Fast Startup doesn't reset that.
pub fn signed_in_at() -> Option<SystemTime> {
    session_info().and_then(|info| filetime(info.LogonTime))
}

/// A line for Windows' debug output, where a tool such as DebugView shows it.
pub fn debug_line(text: &str) {
    unsafe { OutputDebugStringW(&windows::core::HSTRING::from(text)) };
}

fn idle() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&raw mut last) }.as_bool() {
        return Duration::ZERO;
    }
    idle_from_ticks(unsafe { GetTickCount() }, last.dwTime)
}

// MARK: lock and sleep

fn session_info() -> Option<WTSINFOEX_LEVEL1_W> {
    let (mut buffer, mut bytes) = (PWSTR::null(), 0);
    unsafe {
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &raw mut buffer, &raw mut bytes)
            .ok()?;
        let info = (bytes as usize >= size_of::<WTSINFOEXW>())
            .then(|| buffer.0.cast::<WTSINFOEXW>().read_unaligned())
            .filter(|info| info.Level == 1)
            .map(|info| info.Data.WTSInfoExLevel1);
        WTSFreeMemory(buffer.0.cast());
        info
    }
}

const RETRY: usize = 1;

thread_local! {
    static SESSION: std::cell::RefCell<Option<Signals>> = const { std::cell::RefCell::new(None) };
}

fn watch_session(signals: Signals) {
    SESSION.set(Some(signals));
    let name = w!("Pulse signals");
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(session_message), lpszClassName: name, ..Default::default() };
        RegisterClassW(&raw const class);
        let style = WINDOW_STYLE::default();
        let created = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            name,
            name,
            style,
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        );
        let Ok(hwnd) = created else { return };
        // A message-only window gets no broadcasts, but it does get what it registers for.
        let _ = RegisterSuspendResumeNotification(HANDLE(hwnd.0), DEVICE_NOTIFY_WINDOW_HANDLE);
        hear_the_lock(hwnd);
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&raw const message);
        }
    }
}

/// At sign-in, Pulse can start before the service that reports the lock: try again until it answers.
unsafe fn hear_the_lock(hwnd: HWND) {
    unsafe {
        if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_err() {
            SetTimer(Some(hwnd), RETRY, 5000, None);
            return;
        }
        let _ = KillTimer(Some(hwnd), RETRY);
    }
    // Registered first, so a lock between the two isn't lost. 0 is locked, 1 unlocked, -1 not known.
    if session_info().is_some_and(|info| info.SessionFlags == 0) {
        report(|signals| signals.set_locked(true));
    }
}

fn report(to: impl FnOnce(&Signals)) {
    let signals = SESSION.with_borrow(Clone::clone);
    if let Some(signals) = signals {
        to(&signals);
    }
}

unsafe extern "system" fn session_message(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let event = w.0 as u32;
    match (message, event) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => report(|s| s.set_locked(true)),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => report(|s| s.set_locked(false)),
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => report(|s| s.set_asleep(true)),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => report(|s| s.set_asleep(false)), // sent on every resume
        (WM_TIMER, _) => unsafe { hear_the_lock(hwnd) },
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    LRESULT(1) // handled: TRUE for WM_POWERBROADCAST, not looked at for the others
}

// MARK: microphone

/// What Core Audio's callbacks say. They may neither wait nor let go of an audio object, so they only post one of these
/// and the watching thread does the work.
enum Heard {
    /// A session appeared or started recording.
    Look,
    /// A session stopped recording.
    Stopped(String),
    /// A microphone came or went, or the audio service restarted.
    Devices,
}

#[implement(IAudioSessionNotification)]
struct NewSession(Sender<Heard>);

impl IAudioSessionNotification_Impl for NewSession_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        let _ = self.0.send(Heard::Look);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct SessionEvents {
    id: String,
    to: Sender<Heard>,
}

impl IAudioSessionEvents_Impl for SessionEvents_Impl {
    fn OnStateChanged(&self, state: AudioSessionState) -> Result<()> {
        let active = state == AudioSessionStateActive;
        let _ = self.to.send(if active { Heard::Look } else { Heard::Stopped(self.id.clone()) });
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        let _ = self.to.send(Heard::Devices);
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvents(Sender<Heard>);

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Heard::Devices);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Heard::Devices);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Heard::Devices);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(()) // every active microphone is watched, not just the default one
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// One microphone's sessions, and Pulse's registration for new ones.
struct Microphone {
    manager: IAudioSessionManager2,
    new_sessions: IAudioSessionNotification,
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = unsafe { self.manager.UnregisterSessionNotification(&self.new_sessions) };
    }
}

/// Pulse's registration for one session's events.
struct Listening {
    session: IAudioSessionControl2,
    events: IAudioSessionEvents,
}

impl Drop for Listening {
    fn drop(&mut self) {
        let _ = unsafe { self.session.UnregisterAudioSessionNotification(&self.events) };
    }
}

fn watch_microphone(signals: &Signals) {
    // Core Audio sends session events only to a multithreaded apartment, which is why this isn't the UI's thread.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return;
    }
    let (to, from) = channel();
    let mut watch = Watch { to, devices: None, microphones: Vec::new(), sessions: HashMap::new(), heard: false };
    let (mut stopped, mut reopen) = (Vec::new(), true);
    loop {
        if reopen {
            watch.open();
        }
        let (recording, heard) = watch.look();
        signals.microphone(|m: &mut MicrophoneTracker| {
            stopped.drain(..).for_each(|id: String| m.stopped(&id));
            m.sample(recording, heard, Instant::now());
        });
        // Asleep until something happens. Only while a registration is missing does the clock look again, often enough
        // that the core still counts an unheard recording as one.
        let first = if heard {
            from.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            from.recv_timeout(Duration::from_secs(5))
        };
        reopen = !watch.heard;
        if matches!(first, Err(RecvTimeoutError::Disconnected)) {
            return;
        }
        for heard in first.into_iter().chain(from.try_iter()) {
            match heard {
                Heard::Look => {}
                Heard::Stopped(id) => stopped.push(id),
                Heard::Devices => reopen = true,
            }
        }
    }
}

struct Watch {
    to: Sender<Heard>,
    devices: Option<(IMMDeviceEnumerator, IMMNotificationClient)>,
    microphones: Vec<Microphone>,
    sessions: HashMap<String, Listening>,
    /// Every microphone reports its new sessions, and Windows its new microphones.
    heard: bool,
}

impl Watch {
    /// Registers with every microphone there is now.
    fn open(&mut self) {
        self.sessions.clear();
        self.microphones.clear();
        self.heard = self.register().is_ok();
    }

    fn register(&mut self) -> Result<()> {
        unsafe {
            if self.devices.is_none() {
                let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let events: IMMNotificationClient = DeviceEvents(self.to.clone()).into();
                devices.RegisterEndpointNotificationCallback(&events)?;
                self.devices = Some((devices, events));
            }
            let Some((devices, _)) = &self.devices else { return Ok(()) };
            let found = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            for i in 0..found.GetCount()? {
                let manager: IAudioSessionManager2 = found.Item(i)?.Activate(CLSCTX_ALL, None)?;
                let new_sessions: IAudioSessionNotification = NewSession(self.to.clone()).into();
                manager.RegisterSessionNotification(&new_sessions)?;
                self.microphones.push(Microphone { manager, new_sessions });
            }
        }
        Ok(())
    }

    /// The sessions of other apps recording now, and whether Pulse will hear of every change to them.
    fn look(&mut self) -> (Vec<Session>, bool) {
        let (mut recording, mut present, mut heard) = (Vec::new(), Vec::new(), self.heard);
        for i in 0..self.microphones.len() {
            let Ok(sessions) = sessions_of(&self.microphones[i].manager) else {
                self.heard = false; // the audio service restarted, or the microphone just went: open them again
                heard = false;
                continue;
            };
            for session in sessions {
                let Some((id, pid)) = identity(&session) else { continue };
                if pid == std::process::id() {
                    continue;
                }
                // Registered before its state is read, so a change between the two is heard.
                if !self.sessions.contains_key(&id) {
                    let events: IAudioSessionEvents = SessionEvents { id: id.clone(), to: self.to.clone() }.into();
                    if unsafe { session.RegisterAudioSessionNotification(&events) }.is_ok() {
                        self.sessions.insert(id.clone(), Listening { session: session.clone(), events });
                    } else {
                        heard = false;
                    }
                }
                let state = unsafe { session.GetState() }.unwrap_or(AudioSessionStateExpired);
                if state != AudioSessionStateExpired {
                    present.push(id.clone());
                }
                if state == AudioSessionStateActive
                    && let Some(path) = program(pid)
                    && can_be_call(&path, &windows_dir())
                {
                    recording.push(Session { id, pid, path });
                }
            }
        }
        self.sessions.retain(|id, _| present.contains(id));
        (recording, heard)
    }
}

fn sessions_of(manager: &IAudioSessionManager2) -> Result<Vec<IAudioSessionControl2>> {
    unsafe {
        let all = manager.GetSessionEnumerator()?;
        // Asking for the count is also what makes Windows start reporting new sessions.
        Ok((0..all.GetCount()?).filter_map(|i| all.GetSession(i).ok()?.cast().ok()).collect())
    }
}

fn identity(session: &IAudioSessionControl2) -> Option<(String, u32)> {
    unsafe {
        let pid = session.GetProcessId().ok()?;
        let raw = session.GetSessionInstanceIdentifier().ok()?;
        let id = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        Some((id?, pid))
    }
}

fn program(pid: u32) -> Option<String> {
    let mut path = vec![0u16; 32_768];
    let mut length = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn windows_dir() -> String {
    let mut path = [0u16; 260];
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut path)) } as usize;
    String::from_utf16_lossy(path.get(..length).unwrap_or_default())
}
