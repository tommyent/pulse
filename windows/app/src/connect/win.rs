//! Connect's windows on WebView2. Every page lives on one thread of its own, started by the first question asked of it.
//! A page has no way into Pulse: no messages, no objects. Pulse asks the page instead. Nothing here is ever logged.

use super::{Browser, Done};
use pulse_core::ProviderId;
use pulse_core::json::obj;
use pulse_core::providers::grok;
use pulse_core::providers::web::{
    CLAUDE_USAGE_SCRIPT, ClaudePage, Gate, GrokSession, Seal, Store, grok_cookie_header, https_host,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler, GetCookiesCompletedHandler,
    LaunchingExternalUriSchemeEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_ABORT, E_POINTER, HLOCAL, HWND, LPARAM, LRESULT, LocalFree, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w};

const CHECK_EVERY: Duration = Duration::from_secs(2);
/// A page that stalls mustn't hold up the readings.
const LOAD_LIMIT: Duration = Duration::from_secs(15);
const START_LIMIT: Duration = Duration::from_secs(30);
/// The longest a reading waits for this thread: a load, an answer, and a start.
const ANSWER_LIMIT: Duration = Duration::from_secs(60);

/// Encrypted by Windows for this user, so the file is no use to another account or on another PC.
pub const SEAL: Seal = Seal {
    close: |bytes| dpapi(bytes, |data, out| unsafe { CryptProtectData(data, None, None, None, None, QUIET, out) }),
    open: |bytes| dpapi(bytes, |data, out| unsafe { CryptUnprotectData(data, None, None, None, None, QUIET, out) }),
};
const QUIET: u32 = CRYPTPROTECT_UI_FORBIDDEN;

fn dpapi(
    bytes: &[u8],
    call: impl Fn(*const CRYPT_INTEGER_BLOB, *mut CRYPT_INTEGER_BLOB) -> Result<()>,
) -> Option<Vec<u8>> {
    let data = CRYPT_INTEGER_BLOB { cbData: bytes.len().try_into().ok()?, pbData: bytes.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    call(&data, &mut out).ok()?;
    // SAFETY: after a success `out` is Windows' own block of that length, freed once after it was copied.
    unsafe {
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(copy)
    }
}

/// Each account has a folder of its own, so that one's Disconnect leaves the other alone.
fn folder(store: &Store, account: ProviderId) -> PathBuf {
    store.dir.join("WebView").join(account.key())
}

/// Clears what an unfinished sign-in or Disconnect left. Only Claude's session is used after its window has closed.
pub fn sweep(store: &Store) {
    let _ = std::fs::remove_dir_all(folder(store, ProviderId::Grok));
    if !store.claude_connected() {
        let _ = std::fs::remove_dir_all(folder(store, ProviderId::Claude));
    }
}

enum Ask {
    Open(ProviderId, Done),
    Usage(Sender<ClaudePage>),
    Clear(ProviderId),
}

pub struct Edge {
    store: Arc<Store>,
    /// Where to ask, and the thread's id to wake it with.
    thread: Mutex<Option<(Sender<Ask>, u32)>>,
}

impl Edge {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store, thread: Mutex::new(None) }
    }

    fn ask(&self, ask: Ask) {
        let mut thread = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        let (asks, id) = thread.get_or_insert_with(|| {
            let (asks, asked) = channel();
            let (ready, id) = channel();
            let store = self.store.clone();
            std::thread::spawn(move || run(&asked, store, &ready));
            (asks, id.recv().unwrap_or(0))
        });
        if asks.send(ask).is_err() {
            *thread = None; // it couldn't start: the next question tries again
            return;
        }
        // SAFETY: only wakes the thread; a wrong id is an error.
        let _ = unsafe { PostThreadMessageW(*id, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

impl Browser for Edge {
    fn open(&self, account: ProviderId, done: Done) {
        self.ask(Ask::Open(account, done));
    }

    fn claude_usage(&self) -> ClaudePage {
        let (answer, page) = channel();
        self.ask(Ask::Usage(answer));
        page.recv_timeout(ANSWER_LIMIT).unwrap_or(ClaudePage::NotLoaded)
    }

    fn clear(&self, account: ProviderId) {
        self.ask(Ask::Clear(account));
    }
}

fn run(asked: &Receiver<Ask>, store: Arc<Store>, ready: &Sender<u32>) {
    let mut msg = MSG::default();
    // SAFETY: this thread is this module's own. Peeking gives it the queue that `ask` posts to.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
    }
    let mut pages = Pages { store, environment: None, claude: None, login: None };
    loop {
        pages.check();
        // Looked for right before sleeping: `wait` may have taken the message that was to wake this thread.
        if let Ok(ask) = asked.try_recv() {
            match ask {
                Ask::Open(account, done) => pages.open(account, done),
                Ask::Usage(answer) => _ = answer.send(pages.claude_usage()),
                Ask::Clear(account) => pages.clear(account),
            }
            continue;
        }
        // SAFETY: an ordinary message loop.
        unsafe {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                return;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Waits for an answer that arrives through this thread's own messages, and keeps its windows alive meanwhile.
fn wait<T>(answer: &Receiver<T>, limit: Duration) -> Option<T> {
    let end = Instant::now() + limit;
    loop {
        if let Ok(value) = answer.try_recv() {
            return Some(value);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        // SAFETY: an ordinary message loop.
        unsafe {
            MsgWaitForMultipleObjects(None, false, left.as_millis().clamp(1, 250) as u32, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

type Callback<T> = Box<dyn FnOnce(Result<()>, Option<T>) -> Result<()>>;

/// A callback that hands its result on, and where it arrives.
fn answer<T: 'static>() -> (Callback<T>, Receiver<Result<T>>) {
    let (sender, receiver) = channel();
    let callback = move |result: Result<()>, value: Option<T>| {
        let _ = sender.send(result.and_then(|()| value.ok_or_else(|| E_POINTER.into())));
        Ok(())
    };
    (Box::new(callback), receiver)
}

// MARK: windows

#[derive(Default)]
struct Shown {
    controller: Option<ICoreWebView2Controller>,
    closed: bool,
}

thread_local! {
    /// This thread's windows, by handle.
    static SHOWN: RefCell<HashMap<isize, Shown>> = RefCell::default();
}

/// Off the screen at once; its owner drops it in the next `check`, when no callback of its page is running.
fn close(hwnd: HWND) {
    SHOWN.with_borrow_mut(|all| all.entry(hwnd.0 as isize).or_default().closed = true);
    // SAFETY: a window of this thread.
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Cloned out: a call to the page can bring another message here.
    let controller = || SHOWN.with_borrow(|all| all.get(&(hwnd.0 as isize)).and_then(|w| w.controller.clone()));
    // SAFETY: Windows calls this on the window's own thread; WM_DPICHANGED's lparam points to a RECT.
    unsafe {
        match msg {
            WM_CLOSE => {
                close(hwnd);
                return LRESULT(0);
            }
            WM_SIZE => {
                if let Some(controller) = controller() {
                    let _ = fill(hwnd, &controller);
                }
            }
            WM_MOVE => {
                if let Some(controller) = controller() {
                    let _ = controller.NotifyParentWindowPositionChanged();
                }
            }
            WM_SETFOCUS => {
                if let Some(controller) = controller() {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_DPICHANGED => {
                let to = *(lparam.0 as *const RECT);
                let (width, height) = (to.right - to.left, to.bottom - to.top);
                let _ = SetWindowPos(hwnd, None, to.left, to.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// # Safety
/// `hwnd` is a window of this thread.
unsafe fn fill(hwnd: HWND, controller: &ICoreWebView2Controller) -> Result<()> {
    let mut client = RECT::default();
    // SAFETY: the caller's.
    unsafe {
        GetClientRect(hwnd, &mut client)?;
        controller.SetBounds(client)
    }
}

/// A window, hidden until `Page::show`, and destroyed when dropped.
struct Window(HWND);

impl Window {
    /// `size` is the page's, in points.
    fn new(title: &str, size: (i32, i32)) -> Result<Self> {
        // SAFETY: plain calls; registering the class again fails harmlessly.
        unsafe {
            let module = GetModuleHandleW(None)?.into();
            let class = w!("Pulse sign-in");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: HBRUSH(6 as _), // COLOR_WINDOW + 1
                lpszClassName: class,
                ..Default::default()
            });
            let dpi = GetDpiForSystem();
            let scaled = |points: i32| points * dpi as i32 / 96;
            let mut frame = RECT { right: scaled(size.0), bottom: scaled(size.1), ..Default::default() };
            AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi)?;
            let mut area = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), Default::default())?;
            let width = (frame.right - frame.left).min(area.right - area.left);
            let height = (frame.bottom - frame.top).min(area.bottom - area.top);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                &HSTRING::from(title),
                WS_OVERLAPPEDWINDOW,
                (area.left + area.right - width) / 2,
                (area.top + area.bottom - height) / 2,
                width,
                height,
                None,
                None,
                Some(module),
                None,
            )?;
            SHOWN.with_borrow_mut(|all| all.insert(hwnd.0 as isize, Shown::default()));
            Ok(Self(hwnd))
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let shown = SHOWN.with_borrow_mut(|all| all.remove(&(self.0.0 as isize)));
        // SAFETY: this thread's own window and page, ended once and in this order.
        unsafe {
            if let Some(controller) = shown.and_then(|s| s.controller) {
                let _ = controller.Close();
            }
            let _ = DestroyWindow(self.0);
        }
    }
}

/// A web page in a window of its own.
struct Page {
    window: Window,
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
}

impl Page {
    fn new(environment: &ICoreWebView2Environment, title: &str, size: (i32, i32)) -> Result<Self> {
        let window = Window::new(title, size)?;
        let (callback, controller) = answer();
        // SAFETY: this thread's window; the callback comes back on this thread.
        unsafe {
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(callback);
            environment.CreateCoreWebView2Controller(window.0, &handler)?;
        }
        Self::of(window, wait(&controller, START_LIMIT).ok_or(E_ABORT)??)
    }

    fn of(window: Window, controller: ICoreWebView2Controller) -> Result<Self> {
        // SAFETY: a live controller of this thread.
        unsafe {
            controller.SetIsVisible(false)?;
            fill(window.0, &controller)?;
            let view = controller.CoreWebView2()?;
            SHOWN.with_borrow_mut(|all| {
                all.entry(window.0.0 as isize).or_default().controller = Some(controller.clone());
            });
            Ok(Self { window, controller, view })
        }
    }

    fn show(&self) {
        // SAFETY: this thread's window. Pulse was just clicked in, so Windows lets it come forward.
        unsafe {
            let _ = self.controller.SetIsVisible(true);
            let _ = ShowWindow(self.window.0, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(self.window.0);
            let _ = self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }

    fn closed(&self) -> bool {
        SHOWN.with_borrow(|all| all.get(&(self.window.0.0 as isize)).is_none_or(|w| w.closed))
    }
}

// MARK: what a page may do

type Rules = Rc<RefCell<Gate>>;

fn text(read: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

fn flag(read: impl FnOnce(*mut BOOL) -> Result<()>) -> Result<bool> {
    let mut value = BOOL(0);
    read(&mut value)?;
    Ok(value.as_bool())
}

/// A link the sign-in window doesn't follow, such as the terms of service, opens in the user's own browser.
fn elsewhere(url: &str, clicked: bool) {
    if clicked && https_host(url).is_some() {
        // SAFETY: a plain call. `https_host` made sure Windows sees a web address and nothing it could run.
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    }
}

/// Keeps a page to the sign-in sites and away from Pulse and the PC.
fn restrict(view: &ICoreWebView2, rules: &Rules) -> Result<()> {
    let mut token = 0;
    // SAFETY: a live page of this thread; every callback comes back on it.
    unsafe {
        let settings = view.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
            settings.SetIsPasswordAutosaveEnabled(false)?;
            settings.SetIsGeneralAutofillEnabled(false)?;
        }
        let gate = rules.clone();
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let target =
                    || Ok::<_, windows::core::Error>((text(|v| args.Uri(v))?, flag(|v| args.IsRedirected(v))?));
                // What can't be read isn't followed.
                let (url, redirected) = target().unwrap_or_default();
                if gate.borrow_mut().allows(&url, redirected) {
                    return Ok(());
                }
                args.SetCancel(true)?;
                elsewhere(&url, !redirected && flag(|v| args.IsUserInitiated(v)).unwrap_or(false));
                Ok(())
            })),
            &mut token,
        )?;
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                args.map_or(Ok(()), |args| args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY))
            })),
            &mut token,
        )?;
        if let Ok(view) = view.cast::<ICoreWebView2_4>() {
            view.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |args| args.SetCancel(true))
                })),
                &mut token,
            )?;
        }
        if let Ok(view) = view.cast::<ICoreWebView2_18>() {
            view.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |args| args.SetCancel(true))
                })),
                &mut token,
            )?;
        }
    }
    Ok(())
}

/// The one pop-up a sign-in has open.
type PopUp = Rc<RefCell<Option<Page>>>;

/// Google and others sign in in a pop-up that answers the page that opened it, so it has to be a page of ours.
fn allow_pop_ups(
    view: &ICoreWebView2,
    environment: &ICoreWebView2Environment,
    rules: &Rules,
    pop_up: &PopUp,
) -> Result<()> {
    let (environment, rules, pop_up) = (environment.clone(), rules.clone(), pop_up.clone());
    let mut token = 0;
    // SAFETY: a live page of this thread; every callback comes back on it.
    unsafe {
        let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            args.SetHandled(true)?; // never a window of the browser's own
            let url = text(|v| args.Uri(v))?;
            if !rules.borrow_mut().allows(&url, false) {
                elsewhere(&url, flag(|v| args.IsUserInitiated(v)).unwrap_or(false));
                return Ok(());
            }
            let window = Window::new("Sign in", (480, 640))?;
            let hwnd = window.0;
            let deferral = args.GetDeferral()?;
            // Not waited for here: the page is held up until this callback returns.
            let (later, own, rules, pop_up) = (deferral.clone(), environment.clone(), rules.clone(), pop_up.clone());
            let ready = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
                let shown = result.and_then(|()| {
                    let page = Page::of(window, controller.ok_or(E_POINTER)?)?;
                    restrict(&page.view, &rules)?;
                    allow_pop_ups(&page.view, &own, &rules, &pop_up)?;
                    let mut token = 0;
                    page.view.add_WindowCloseRequested(
                        &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                            close(hwnd);
                            Ok(())
                        })),
                        &mut token,
                    )?;
                    args.SetNewWindow(&page.view)?;
                    page.show();
                    let before = pop_up.replace(Some(page));
                    drop(before);
                    Ok(())
                });
                later.Complete()?;
                shown
            }));
            environment.CreateCoreWebView2Controller(hwnd, &ready).or_else(|_| deferral.Complete())
        }));
        view.add_NewWindowRequested(&handler, &mut token)
    }
}

// MARK: the sign-ins

/// claude.ai's hidden page, which stays signed in and asks as a browser does: claude.ai turns a plain request away.
struct Claude {
    page: Page,
    loading: Rc<Cell<bool>>,
    loaded: Rc<Cell<bool>>,
    finished: Receiver<()>,
}

struct Login {
    account: ProviderId,
    page: Page,
    pop_up: PopUp,
    done: Done,
    next_check: Instant,
    timer: usize,
    /// Grok's cookies on trial against its real quota numbers, on another thread.
    trial: Option<Receiver<Option<GrokSession>>>,
}

struct Pages {
    store: Arc<Store>,
    /// Claude's, shared by its window and its hidden page: they have to see the same session.
    environment: Option<ICoreWebView2Environment>,
    claude: Option<Claude>,
    login: Option<Login>,
}

impl Pages {
    fn environment(&mut self, account: ProviderId) -> Result<ICoreWebView2Environment> {
        if let Some(environment) = self.environment.as_ref().filter(|_| account == ProviderId::Claude) {
            return Ok(environment.clone());
        }
        let (callback, environment) = answer();
        // SAFETY: the callback comes back on this thread.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(folder(&self.store, account).as_os_str()),
                None,
                &CreateCoreWebView2EnvironmentCompletedHandler::create(callback),
            )?;
        }
        let environment: ICoreWebView2Environment = wait(&environment, START_LIMIT).ok_or(E_ABORT)??;
        if account == ProviderId::Claude {
            self.environment = Some(environment.clone());
        }
        Ok(environment)
    }

    fn open(&mut self, account: ProviderId, done: Done) {
        if let Some(login) = self.login.as_ref().filter(|l| !l.page.closed()) {
            return login.page.show();
        }
        self.end(false);
        if let Err(error) = self.start(account, done) {
            self.clear(account);
            // SAFETY: a plain message box on this thread.
            unsafe {
                let title = HSTRING::from(title(account));
                MessageBoxW(None, &HSTRING::from(trouble(&error)), &title, MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
            }
        }
    }

    fn start(&mut self, account: ProviderId, done: Done) -> Result<()> {
        // A folder that Disconnect couldn't remove would sign the old account in again.
        if !self.keeps(account) && !self.remove(account) {
            return Err(E_ABORT.into());
        }
        let environment = self.environment(account)?;
        let page = Page::new(&environment, title(account), (500, 680))?;
        let (rules, pop_up) = (Rules::default(), PopUp::default());
        restrict(&page.view, &rules)?;
        allow_pop_ups(&page.view, &environment, &rules, &pop_up)?;
        let address =
            if account == ProviderId::Claude { w!("https://claude.ai/login") } else { w!("https://grok.com") };
        // SAFETY: a live page of this thread. The timer wakes `run`'s loop, and `end` stops it.
        let timer = unsafe {
            page.view.Navigate(address)?;
            SetTimer(None, 0, CHECK_EVERY.as_millis() as u32, None)
        };
        page.show();
        let next_check = Instant::now() + CHECK_EVERY;
        self.login = Some(Login { account, page, pop_up, done, next_check, timer, trial: None });
        Ok(())
    }

    /// Every two seconds while a sign-in window is open: these sites sign in without loading a new page.
    fn check(&mut self) {
        let Some(login) = &mut self.login else { return };
        let gone = login.pop_up.borrow().as_ref().is_some_and(Page::closed);
        if gone {
            let pop_up = login.pop_up.take();
            drop(pop_up);
        }
        if login.page.closed() {
            return self.end(false);
        }
        if Instant::now() < login.next_check {
            return;
        }
        let connected = match login.account {
            ProviderId::Claude => {
                matches!(self.claude_usage(), ClaudePage::Usage(_))
                    && !self.closed()
                    && self.store.connect_claude().is_ok()
            }
            _ => self.grok_connected(),
        };
        if connected {
            return self.end(true);
        }
        if let Some(login) = &mut self.login {
            login.next_check = Instant::now() + CHECK_EVERY;
        }
    }

    /// The person closed the window while its check was running.
    fn closed(&self) -> bool {
        self.login.as_ref().is_none_or(|l| l.page.closed())
    }

    /// Guests get cookies too: only a session with real quota numbers is a sign-in.
    fn grok_connected(&mut self) -> bool {
        let Some(login) = &mut self.login else { return false };
        match login.trial.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return false,
            Some(Ok(Some(session))) => return self.store.connect_grok(&session).is_ok(),
            _ => login.trial = None,
        }
        let view = login.page.view.clone();
        let session = cookies(&view)
            .ok()
            .and_then(|all| grok_cookie_header(&all))
            .and_then(|cookies| Some(GrokSession { cookies, user_agent: user_agent(&view).ok()? }));
        if let (Some(session), Some(login)) = (session, &mut self.login) {
            let (sender, trial) = channel();
            login.trial = Some(trial);
            std::thread::spawn(move || {
                let good = grok::web_windows(&pulse_core::UreqClient::new(), &session).is_ok();
                let _ = sender.send(good.then_some(session));
            });
        }
        false
    }

    fn end(&mut self, connected: bool) {
        let Some(login) = self.login.take() else { return };
        // SAFETY: the timer `start` set on this thread.
        let _ = unsafe { KillTimer(None, login.timer) };
        let Login { account, page, pop_up, done, .. } = login;
        let pop_up = pop_up.take();
        drop((pop_up, page));
        if connected {
            done();
        }
        if !self.keeps(account) {
            self.remove(account);
        }
    }

    /// Grok's session is the saved cookies, so its folder goes with its window. An unfinished sign-in leaves nothing.
    fn keeps(&self, account: ProviderId) -> bool {
        account == ProviderId::Claude && self.store.claude_connected()
    }

    fn clear(&mut self, account: ProviderId) {
        if self.login.as_ref().is_some_and(|l| l.account == account) {
            self.end(false);
        }
        self.remove(account);
    }

    /// Whether the account's folder is gone. The browser holds its files for a moment after its last page has closed.
    fn remove(&mut self, account: ProviderId) -> bool {
        if account == ProviderId::Claude {
            self.claude = None;
            self.environment = None;
        }
        let folder = folder(&self.store, account);
        let (_quiet, nothing) = channel::<()>();
        for _ in 0..40 {
            match std::fs::remove_dir_all(&folder) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => _ = wait(&nothing, Duration::from_millis(250)),
                _ => return true,
            }
        }
        false
    }

    fn claude_usage(&mut self) -> ClaudePage {
        let page = self.ask_claude().unwrap_or(ClaudePage::NotLoaded);
        if page == ClaudePage::NotLoaded && self.claude.as_ref().is_some_and(|c| c.loaded.get()) {
            self.claude = None; // it loaded once and doesn't answer: a new one next time
            self.environment = None;
        }
        page
    }

    fn ask_claude(&mut self) -> Result<ClaudePage> {
        if self.claude.is_none() {
            let environment = self.environment(ProviderId::Claude)?;
            self.claude = Some(Claude::new(&environment)?);
        }
        let claude = self.claude.as_ref().ok_or(E_POINTER)?;
        if !claude.load()? {
            return Ok(ClaudePage::NotLoaded);
        }
        let question = obj([
            ("expression", CLAUDE_USAGE_SCRIPT.into()),
            ("awaitPromise", true.into()),
            ("returnByValue", true.into()),
        ]);
        let (sender, reply) = channel();
        // SAFETY: a live page of this thread; the callback comes back on it.
        unsafe {
            claude.page.view.CallDevToolsProtocolMethod(
                w!("Runtime.evaluate"),
                &HSTRING::from(question.to_pretty()),
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, reply| {
                    let _ = sender.send(result.map(|()| reply));
                    Ok(())
                })),
            )?;
        }
        Ok(ClaudePage::from_reply(&wait(&reply, LOAD_LIMIT).ok_or(E_ABORT)??))
    }
}

impl Claude {
    fn new(environment: &ICoreWebView2Environment) -> Result<Self> {
        let page = Page::new(environment, "Pulse and claude.ai", (500, 680))?; // never shown
        restrict(&page.view, &Rules::default())?;
        let (loading, loaded) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let (sender, finished) = channel();
        let (still, good) = (loading.clone(), loaded.clone());
        let mut token = 0;
        // SAFETY: a live page of this thread; the callback comes back on it.
        unsafe {
            page.view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    still.set(false);
                    good.set(args.is_some_and(|args| flag(|v| args.IsSuccess(v)).unwrap_or(false)));
                    let _ = sender.send(());
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(Self { page, loading, loaded, finished })
    }

    /// Whether a page of claude.ai's is there to ask from: its smallest one.
    fn load(&self) -> Result<bool> {
        let end = Instant::now() + LOAD_LIMIT;
        if !self.loaded.get() && !self.loading.replace(true) {
            // SAFETY: a live page of this thread.
            unsafe { self.page.view.Navigate(w!("https://claude.ai/robots.txt"))? };
        }
        // Not only the first load: claude.ai may check the browser on a page of its own first, then load again.
        while !self.loaded.get() {
            let left = end.saturating_duration_since(Instant::now());
            if wait(&self.finished, left).is_none() {
                return Ok(false); // a slow one keeps going
            }
        }
        // SAFETY: as above.
        let here = text(|v| unsafe { self.page.view.Source(v) })?;
        let right = https_host(&here).as_deref() == Some("claude.ai");
        self.loaded.set(right);
        Ok(right)
    }
}

/// Every cookie in the page's folder, as (domain, name, value).
fn cookies(view: &ICoreWebView2) -> Result<Vec<(String, String, String)>> {
    let (callback, list) = answer::<ICoreWebView2CookieList>();
    // SAFETY: a live page of this thread; the callback comes back on it.
    unsafe {
        let manager = view.cast::<ICoreWebView2_2>()?.CookieManager()?;
        manager.GetCookies(PCWSTR::null(), &GetCookiesCompletedHandler::create(callback))?;
        let list = wait(&list, LOAD_LIMIT).ok_or(E_ABORT)??;
        let mut count = 0;
        list.Count(&mut count)?;
        (0..count)
            .map(|i| {
                let cookie = list.GetValueAtIndex(i)?;
                Ok((text(|v| cookie.Domain(v))?, text(|v| cookie.Name(v))?, text(|v| cookie.Value(v))?))
            })
            .collect()
    }
}

fn user_agent(view: &ICoreWebView2) -> Result<String> {
    // SAFETY: a live page of this thread.
    unsafe {
        let settings = view.Settings()?.cast::<ICoreWebView2Settings2>()?;
        text(|v| settings.UserAgent(v))
    }
}

fn title(account: ProviderId) -> &'static str {
    if account == ProviderId::Claude { "Connect Claude" } else { "Connect Grok" }
}

fn trouble(error: &windows::core::Error) -> &'static str {
    // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
    if error.code().0 == 0x8007_0002_u32 as i32 {
        "Connect needs the Microsoft Edge WebView2 Runtime, and this PC doesn't have it. Install it from Microsoft, then choose Connect again."
    } else {
        "Pulse couldn't open the sign-in window. Try again in a moment."
    }
}
