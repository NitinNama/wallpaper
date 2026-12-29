//! The main window with the gallery. Its surface is the HTML of the browser version (folder `ui`), so it is the only part that uses
//! WebView2, the browser of Windows. It only runs while the window is open: closing the window ends its processes.

use crate::app::{self, App};
use crate::library::{BUILTIN_HOST, COMMUNITY_HOST, MEDIA_HOST, UI_HOST, USER_HOST, builtin_dir, community_dir, ui_dir, user_dir};
use crate::server::{self, Site};
use crate::settings::{self, Values};
use crate::{community, image, import, loc, system, win};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::io::{Seek, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{IStream, STGM_READ, STGM_SHARE_DENY_NONE};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, SHCreateMemStream, SHCreateStreamOnFileEx};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Result, s, w};

pub struct Gallery {
    pub hwnd: HWND,
}

struct View {
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
}
thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}
/// The browser of the window, without keeping it borrowed
fn view() -> Option<(ICoreWebView2Controller, ICoreWebView2)> {
    VIEW.with_borrow(|v| v.as_ref().map(|v| (v.controller.clone(), v.core.clone())))
}

const CLASS: PCWSTR = w!("AsciiLive.Gallery");

impl Gallery {
    pub fn open(theme: String) -> std::result::Result<Gallery, String> {
        unsafe {
            let dark = theme == "dark" || (theme != "light" && win::dark_mode());
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: app::instance(), lpszClassName: CLASS, hIcon: app::icon(false), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&class);
            let h = CreateWindowExW(WS_EX_APPWINDOW, CLASS, w!("AsciiLive"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, Some(app::instance()), None).map_err(|e| e.message())?;
            title_bar(h, dark);
            // In the middle of its monitor, never larger than the free part of it
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
            let a = m.rcWork;
            let k = GetDpiForWindow(h) as i32;
            let (w, hh) = ((1320 * k / 96).min(a.right - a.left), (840 * k / 96).min(a.bottom - a.top));
            _ = SetWindowPos(h, None, a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - hh) / 2, w, hh, SWP_NOZORDER);
            _ = ShowWindow(h, SW_SHOWNORMAL);
            _ = SetForegroundWindow(h);
            start(h, 0);
            Ok(Gallery { hwnd: h })
        }
    }
    pub fn show(&self) {
        unsafe {
            _ = ShowWindow(self.hwnd, if IsIconic(self.hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
            _ = SetForegroundWindow(self.hwnd);
        }
    }
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
    }
    pub fn post(&self, v: &Value) {
        if let Some((_, core)) = view() {
            unsafe { _ = core.PostWebMessageAsJson(&HSTRING::from(v.to_string())) };
        }
    }
}
impl Drop for Gallery {
    fn drop(&mut self) {
        // The browser takes a while to end
        unsafe { _ = ShowWindow(self.hwnd, SW_HIDE) };
        close_view();
        unsafe { _ = DestroyWindow(self.hwnd) };
    }
}
fn close_view() {
    if let Some(v) = VIEW.take() {
        unsafe { _ = v.controller.Close() };
    }
}

/// Title bar in the colour of the gallery (Windows 10 20H1 and later)
fn title_bar(h: HWND, dark: bool) {
    let (on, caption) = (dark as i32, if dark { 0x00100F0Fu32 } else { 0x00F1EFEF });
    unsafe {
        _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &on as *const i32 as _, 4);
        _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(35), &caption as *const u32 as _, 4);
        // Colour until the page is there
        let old = SetClassLongPtrW(h, GCLP_HBRBACKGROUND, CreateSolidBrush(COLORREF(if dark { 0x00100F0F } else { 0x00F8F7F7 })).0 as isize);
        if old != 0 {
            _ = DeleteObject(HGDIOBJ(old as _));
        }
    }
}

extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_SIZE => {
                if let Some((c, _)) = view() {
                    // Minimised: the previews rest
                    _ = c.SetIsVisible(wp.0 != SIZE_MINIMIZED as usize);
                    fit(h, &c);
                }
            }
            WM_MOVE => {
                if let Some((c, _)) = view() {
                    _ = c.NotifyParentWindowPositionChanged();
                }
            }
            WM_SETFOCUS => {
                if let Some((c, _)) = view() {
                    _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_GETMINMAXINFO => {
                let k = GetDpiForWindow(h) as i32;
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 960 * k / 96, y: 600 * k / 96 };
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = *(lp.0 as *const RECT);
                _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_CLOSE => {
                app::later(App::gallery_closed);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}
fn fit(h: HWND, c: &ICoreWebView2Controller) {
    let mut r = RECT::default();
    unsafe {
        _ = GetClientRect(h, &mut r);
        if r.right > 0 && r.bottom > 0 {
            _ = c.SetBounds(r);
        }
    }
}

// ---------------------------------------------------------------- Browser

/// The browser only resolves these names. The Content-Security-Policy alone is not enough, because speculative loading and
/// redirects do not follow it. Behind a proxy this cannot be used, there the proxy resolves the names.
const NETWORK_LOCK: &str = "--host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE *.asciilive.example , EXCLUDE *.open-meteo.com , EXCLUDE samet04.github.io\" ";
const NO_WEBRTC: &str = "(()=>{for(const k of ['RTCPeerConnection','webkitRTCPeerConnection','RTCDataChannel','RTCIceTransport','RTCDtlsTransport','WebTransport'])\
    try{delete window[k];Object.defineProperty(window,k,{value:undefined,writable:false,configurable:false})}catch(e){}})()";
/// The old browser process still ends, with other options
const BUSY: HRESULT = HRESULT(0x8007139Fu32 as i32);

fn has_proxy() -> bool {
    use windows::Win32::Networking::WinHttp::*;
    let mut c = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    let ok = unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut c) }.is_ok();
    let mut any = false;
    for p in [c.lpszProxy, c.lpszProxyBypass, c.lpszAutoConfigUrl] {
        if !p.is_null() {
            any |= p != c.lpszProxyBypass;
            unsafe { _ = GlobalFree(Some(HGLOBAL(p.0 as _))) };
        }
    }
    ok && any
}

fn start(h: HWND, attempt: u32) {
    let window = h.0 as isize;
    let r = environment(Box::new(move |r, env| {
        let h = HWND(window as _);
        let Some(env) = env.filter(|_| r.is_ok()) else { return failed(h, attempt, r.err().unwrap_or(E_FAIL.into())) };
        let own = env.clone();
        let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, c| {
            let h = HWND(window as _);
            match c.filter(|_| r.is_ok()) {
                // The window may have been closed meanwhile
                Some(c) if unsafe { IsWindow(Some(h)) }.as_bool() => ready(h, &own, c),
                Some(c) => unsafe { c.Close() },
                None => failed(h, attempt, r.err().unwrap_or(E_FAIL.into())),
            }
        }));
        unsafe { env.CreateCoreWebView2Controller(h, &done) }
    }));
    if let Err(e) = r {
        _ = failed(h, attempt, e);
    }
}

fn failed(h: HWND, attempt: u32, e: windows::core::Error) -> Result<()> {
    if e.code() == BUSY && attempt < 20 {
        let h = h.0 as isize;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            app::free(move || {
                if unsafe { IsWindow(Some(HWND(h as _))) }.as_bool() {
                    start(HWND(h as _), attempt + 1);
                }
            });
        });
        return Ok(());
    }
    crate::log(&format!("WebView2: {}", e.message()));
    app::later(App::gallery_closed);
    app::free(|| {
        if win::message(None, &loc::get("webview2Missing"), MB_YESNO | MB_ICONWARNING) == IDYES {
            win::open("https://developer.microsoft.com/microsoft-edge/webview2/");
        }
    });
    Ok(())
}

type Ready = Box<dyn FnOnce(Result<()>, Option<ICoreWebView2Environment>) -> Result<()>>;

fn environment(ready: Ready) -> Result<()> {
    type Create = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut std::ffi::c_void, *mut std::ffi::c_void) -> HRESULT;
    let network = app::with(|a| a.settings.user_network).unwrap_or(false);
    let folder = if settings::own_data_dir() { settings::data_dir().clone() } else { win::folder(&FOLDERID_LocalAppData).join("AsciiLive") }.join("WebView2");
    let options = CoreWebView2EnvironmentOptions::default();
    let lock = if network || has_proxy() { "" } else { NETWORK_LOCK };
    unsafe {
        options.set_additional_browser_arguments(format!("{lock}--force-webrtc-ip-handling-policy=disable_non_proxied_udp --autoplay-policy=no-user-gesture-required"));
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(ready);
        // Loaded by hand, so that wallpapers run even without this file
        let lib = LoadLibraryExW(&HSTRING::from(crate::exe_dir().join("WebView2Loader.dll").as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH)?;
        let f = GetProcAddress(lib, s!("CreateCoreWebView2EnvironmentWithOptions")).ok_or_else(windows::core::Error::from_thread)?;
        let f: Create = std::mem::transmute(f);
        f(PCWSTR::null(), PCWSTR(HSTRING::from(folder.as_os_str()).as_ptr()), options.as_raw(), handler.as_raw()).ok()
    }
}

fn text(f: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut p = PWSTR::null();
    if f(&mut p).is_ok() && !p.is_null() { take_pwstr(p) } else { String::new() }
}
/// Host of an https address, in lower case
fn host(url: &str) -> Option<String> {
    let u = url.strip_prefix("https://")?;
    Some(u[..u.find(['/', '?', '#']).unwrap_or(u.len())].to_lowercase())
}
/// May a page be shown? The window itself only shows the gallery, because that controls the app; frames also show wallpapers.
fn is_page(url: &str, only_gallery: bool) -> bool {
    if url.starts_with("about:") {
        return true;
    }
    match host(url) {
        Some(h) if only_gallery => h == UI_HOST,
        Some(h) => h.ends_with(".asciilive.example") && h != MEDIA_HOST,
        None => !only_gallery && (url.starts_with("blob:") || url.starts_with("data:")),
    }
}

fn ready(h: HWND, env: &ICoreWebView2Environment, controller: ICoreWebView2Controller) -> Result<()> {
    unsafe {
        let core = controller.CoreWebView2()?;
        fit(h, &controller);
        if let Ok(c) = controller.cast::<ICoreWebView2Controller2>() {
            _ = c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 15, G: 15, B: 16 });
        }
        VIEW.set(Some(View { controller, core: core.clone() }));

        let map: ICoreWebView2_3 = core.cast()?;
        for (host, dir) in [(BUILTIN_HOST, builtin_dir()), (UI_HOST, ui_dir()), (MEDIA_HOST, user_dir())] {
            map.SetVirtualHostNameToFolderMapping(&HSTRING::from(host), &HSTRING::from(dir.as_os_str()), COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW)?;
        }
        serve(env, &core)?;
        restrict(&core)?;

        let s = core.Settings()?;
        let dev = crate::dev_mode();
        s.SetAreDefaultContextMenusEnabled(false)?;
        s.SetIsZoomControlEnabled(false)?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetAreDefaultScriptDialogsEnabled(false)?;
        s.SetAreDevToolsEnabled(dev)?;
        s.SetAreHostObjectsAllowed(false)?;
        if let Ok(s) = s.cast::<ICoreWebView2Settings3>() {
            s.SetAreBrowserAcceleratorKeysEnabled(dev)?;
        }
        if let Ok(s) = s.cast::<ICoreWebView2Settings4>() {
            s.SetIsGeneralAutofillEnabled(false)?;
            s.SetIsPasswordAutosaveEnabled(false)?;
        }
        if let Ok(s) = s.cast::<ICoreWebView2Settings6>() {
            s.SetIsPinchZoomEnabled(false)?;
            s.SetIsSwipeNavigationEnabled(false)?;
        }

        let mut token = 0;
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(|_, e| {
                let Some(e) = e else { return Ok(()) };
                // Commands are only taken from the gallery itself
                if host(&text(|p| e.Source(p))).as_deref() == Some(UI_HOST) {
                    if let Ok(m) = serde_json::from_str::<Value>(&text(|p| e.WebMessageAsJson(p))) {
                        let files = dropped(&e);
                        app::later(move |a| command(a, m, files));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let window = h.0 as isize;
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, e| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                if let Some(e) = e {
                    _ = e.ProcessFailedKind(&mut kind);
                }
                crate::log(&format!("gallery: browser process failed ({})", kind.0));
                let gone = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                if gone || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                        app::free(move || {
                            let h = HWND(window as _);
                            if !IsWindow(Some(h)).as_bool() {
                            } else if gone {
                                close_view();
                                start(h, 0);
                            } else if let Some((_, core)) = view() {
                                _ = core.Reload();
                            }
                        });
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.Navigate(&HSTRING::from(format!("https://{UI_HOST}/gallery.html")))
    }
}

/// Paths of files that were dropped on the window. Only WebView2 knows them, not the page.
fn dropped(e: &ICoreWebView2WebMessageReceivedEventArgs) -> Vec<PathBuf> {
    unsafe {
        let read = || -> Result<Vec<PathBuf>> {
            let list = e.cast::<ICoreWebView2WebMessageReceivedEventArgs2>()?.AdditionalObjects()?;
            let mut n = 0;
            list.Count(&mut n)?;
            Ok((0..n).filter_map(|i| list.GetValueAtIndex(i).ok()?.cast::<ICoreWebView2File>().ok()).map(|f| PathBuf::from(text(|p| f.Path(p)))).filter(|p| p.is_file()).collect())
        };
        read().unwrap_or_default()
    }
}

/// Wallpapers of the user and of the community are served file by file with a strict policy.
fn serve(env: &ICoreWebView2Environment, core: &ICoreWebView2) -> Result<()> {
    unsafe {
        for host in [USER_HOST, COMMUNITY_HOST] {
            let all = HSTRING::from(format!("https://{host}/*"));
            match core.cast::<ICoreWebView2_22>() {
                Ok(c) => c.AddWebResourceRequestedFilterWithRequestSourceKinds(&all, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL)?,
                Err(_) => core.AddWebResourceRequestedFilter(&all, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
            }
        }
        let (env, mut token) = (env.clone(), 0);
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, e| {
                let Some(e) = e else { return Ok(()) };
                let r = e.Request()?;
                let url = text(|p| r.Uri(p));
                let headers = r.Headers()?;
                let range = text(|p| headers.GetHeader(w!("Range"), p));
                let (shared, media) = (builtin_dir(), Some(MEDIA_HOST));
                let a = match host(&url).as_deref() {
                    Some(USER_HOST) => {
                        let network = app::with(|a| a.settings.user_network).unwrap_or(false);
                        server::serve(&url, Some(range.as_str()).filter(|r| !r.is_empty()), &Site { host: USER_HOST, root: &user_dir(), shared: &shared, network, media })
                    }
                    Some(COMMUNITY_HOST) => server::serve(&url, Some(range.as_str()).filter(|r| !r.is_empty()), &Site { host: COMMUNITY_HOST, root: &community_dir(), shared: &shared, network: false, media: None }),
                    _ => return Ok(()),
                };
                let body = a.body.and_then(|b| stream(b).ok());
                e.SetResponse(&env.CreateWebResourceResponse(body.as_ref(), a.status, &HSTRING::from(a.reason), &HSTRING::from(a.headers))?)
            })),
            &mut token,
        )
    }
}

/// A whole file is read while it is sent, a part of it comes from memory.
fn stream((path, from, n): (PathBuf, u64, u64)) -> std::io::Result<IStream> {
    use std::io::Read;
    let mut f = std::fs::File::open(&path)?;
    let all = f.metadata()?.len() == n;
    if all && n > 1 << 20 {
        return Ok(unsafe { SHCreateStreamOnFileEx(&HSTRING::from(path.as_os_str()), (STGM_READ | STGM_SHARE_DENY_NONE).0, 0, false, None) }?);
    }
    f.seek(std::io::SeekFrom::Start(from))?;
    let mut data = Vec::with_capacity(n as usize);
    f.take(n).read_to_end(&mut data)?;
    unsafe { SHCreateMemStream(Some(&data)) }.ok_or(std::io::ErrorKind::OutOfMemory.into())
}

/// Pages get no permissions, no downloads, no windows, and do not start other programs.
fn restrict(core: &ICoreWebView2) -> Result<()> {
    unsafe {
        let mut token = 0;
        core.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(|_, e| e.map_or(Ok(()), |e| e.SetHandled(true)))), &mut token)?;
        let navigate = |only| {
            NavigationStartingEventHandler::create(Box::new(move |_, e| match e {
                Some(e) if !is_page(&text(|p| e.Uri(p)), only) => e.SetCancel(true),
                _ => Ok(()),
            }))
        };
        core.add_NavigationStarting(&navigate(true), &mut token)?;
        core.add_FrameNavigationStarting(&navigate(false), &mut token)?;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, e| {
                let Some(e) = e else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                e.PermissionKind(&mut kind)?;
                e.SetState(if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY })
            })),
            &mut token,
        )?;
        if let Ok(c) = core.cast::<ICoreWebView2_4>() {
            c.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, e| {
                    let Some(e) = e else { return Ok(()) };
                    e.SetCancel(true)?;
                    e.SetHandled(true)
                })),
                &mut token,
            )?;
        }
        if let Ok(c) = core.cast::<ICoreWebView2_18>() {
            c.add_LaunchingExternalUriScheme(&LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, e| e.map_or(Ok(()), |e| e.SetCancel(true)))), &mut token)?;
        }
        // WebRTC does not follow the Content-Security-Policy. AsciiLive does not need it.
        core.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(NO_WEBRTC), &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(()))))
    }
}

// ---------------------------------------------------------------- Commands

fn command(a: &mut App, m: Value, files: Vec<PathBuf>) {
    let t = |k: &str| m[k].as_str();
    let on = |k: &str, d: bool| m[k].as_bool().unwrap_or(d);
    let values = || m["values"].as_object().cloned() as Option<Values>;
    let own = |k: &str| t(k).unwrap_or("").to_string();
    match (t("cmd").unwrap_or(""), t("id")) {
        ("init", _) => a.post_state(None),
        ("apply", Some(id)) => a.apply(id, values(), t("monitor")),
        ("values", Some(id)) => {
            if let Some(v) = values() {
                a.set_values(id, v);
            }
        }
        ("stop", _) => a.stop(t("monitor")),
        ("titlebar", _) => {
            if let Some(g) = &a.gallery {
                title_bar(g.hwnd, on("dark", true));
            }
        }
        ("importPhoto", _) => app::free(import::pick_photos),
        ("importVideo", _) => app::free(import::pick_videos),
        ("importCancel", _) => import::cancel(),
        ("importFiles", _) => app::free(move || import::files(files, false)),
        ("delete", Some(id)) => {
            let id = id.to_string();
            app::free(move || delete(id));
        }
        ("pause", _) => a.set_paused(on("value", false)),
        ("setting", _) => a.set_setting(t("key").unwrap_or(""), &m["value"]),
        ("openFolder", _) => a.open_folder(t("target").unwrap_or("")),
        ("rescan", _) => a.rescan(None),
        ("checkUpdates", _) => crate::updates::check(a, true),
        ("playlist", _) => a.set_playlist(&m["playlist"]),
        ("playlistStep", _) => a.playlist_step(m["dir"].as_i64().unwrap_or(1), true),
        ("hotkey", _) => a.set_hotkey(t("action").unwrap_or(""), t("combo").unwrap_or("")),
        ("hotkeyRecord", _) => a.record_hotkey(on("on", false)),
        ("hotkeysReset", _) => a.reset_hotkeys(),
        ("perf", _) => a.watch_perf(on("on", false)),
        ("dayNight", _) => a.set_day_night(&m["dayNight"]),
        ("pomodoro", _) => a.pomodoro(t("action").unwrap_or("toggle")),
        ("exportLayout", _) => {
            let (json, name) = (own("json"), t("name").unwrap_or("layout").to_string());
            app::free(move || export_layout(json, name));
        }
        ("communityInstall", Some(id)) => install(a, id.to_string(), t("name").unwrap_or(id).to_string()),
        ("saverTest", _) => crate::saver::test(),
        ("clip", _) => {
            let (op, data, name, ext) = (own("op"), own("data"), own("name"), own("ext"));
            app::free(move || {
                if let Err(e) = clip(&op, &data, &name, &ext) {
                    CLIP.lock().unwrap().take();
                    app::later(move |a| a.toast(&(loc::get("exportFailed") + &e.to_string())));
                }
            });
        }
        ("community", _) => win::open(&format!("https://samet04.github.io/AsciiLive/{}community/", if loc::lang() == "de" { "de/" } else { "" })),
        ("lockscreen", _) => a.set_lock_screen(true),
        _ => {}
    }
}

/// Moves a wallpaper of the user to the recycle bin after a question.
fn delete(id: String) {
    let Some(Some((folder, name))) = app::with(|a| {
        let w = a.library.find(Some(&id))?;
        // Only folders of the user and of the community
        let root = match w.source {
            crate::library::Source::User => user_dir(),
            crate::library::Source::Community => community_dir(),
            crate::library::Source::Builtin => return None,
        };
        (w.folder.parent() == Some(root.as_path())).then(|| (w.folder.clone(), w.local_name(loc::lang())))
    }) else {
        return;
    };
    if win::message(system::owner(), &loc::fill("confirmDelete", &[&name]), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
        return;
    }
    app::with(|a| {
        a.forget(&id);
        // The preview may still hold the video open
        a.post(json!({"type": "release", "id": id}));
    });
    std::thread::spawn(move || {
        // Waits at most about five seconds until nothing uses the folder any more. The test is a short rename.
        let probe = folder.with_extension("delete");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if std::fs::rename(&folder, &probe).is_ok() {
                while std::fs::rename(&probe, &folder).is_err() {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                break;
            }
        }
        let r = win::recycle(&folder);
        app::later(move |a| {
            if let Err(e) = r {
                a.toast(&(loc::get("deleteFailed") + &e));
            }
            a.rescan(None);
        });
    });
}

/// The gallery has warned and asked before.
fn install(a: &mut App, slug: String, name: String) {
    if std::mem::replace(&mut a.importing, true) {
        return;
    }
    let post = |name: &str, percent: i32, done: bool| json!({"type": "import", "name": name, "percent": percent, "done": done});
    a.post(post(&name, 0, false));
    a.close_wallpaper(&format!("community/{slug}")); // it gets replaced
    std::thread::spawn(move || {
        let r = community::install(&slug, |p| {
            let m = post(&name, p, false);
            app::later(move |a| a.post(m));
        });
        app::later(move |a| {
            a.importing = false;
            a.post(post("", 100, true));
            match r {
                Ok(id) => {
                    a.rescan(Some(&id));
                    a.toast(&loc::get("communityDone"));
                }
                Err(e) => {
                    crate::log(&format!("community: {e}"));
                    a.toast(&loc::get("communityFailed"));
                    a.sync(false);
                }
            }
        });
    });
}

fn export_layout(json: String, name: String) {
    let Some(path) = system::pick_target(&loc::get("exportTitle"), &loc::get("layoutFiles"), "asciilive", &format!("{name}.asciilive"), None) else { return };
    let text = match std::fs::write(path, json) {
        Ok(()) => loc::get("exported"),
        Err(e) => loc::get("exportFailed") + &e.to_string(),
    };
    app::later(move |a| a.toast(&text));
}

static CLIP: Mutex<Option<(std::fs::File, PathBuf)>> = Mutex::new(None);

/// The gallery sends a finished clip in pieces: begin, data as base64 …, end
fn clip(op: &str, data: &str, name: &str, ext: &str) -> std::io::Result<()> {
    let drop_old = || {
        if let Some((f, p)) = CLIP.lock().unwrap().take() {
            drop(f);
            _ = std::fs::remove_file(p);
        }
    };
    match op {
        "begin" => {
            drop_old();
            let p = std::env::temp_dir().join(format!("AsciiLive-{:08x}.tmp", app::random(u32::MAX)));
            *CLIP.lock().unwrap() = Some((std::fs::File::create_new(&p)?, p));
        }
        "data" => {
            if let Some((f, _)) = CLIP.lock().unwrap().as_mut() {
                f.write_all(&image::base64(data))?;
            }
        }
        "end" if CLIP.lock().unwrap().is_some() => {
            let ext = if ext == "gif" { "gif" } else { "mp4" };
            let dir = system::clip_dir();
            std::fs::create_dir_all(&dir)?;
            if let Some(to) = system::pick_target(&loc::get("clipTitle"), &ext.to_uppercase(), ext, &format!("AsciiLive {name}.{ext}"), Some(&dir)) {
                if let Some((f, p)) = CLIP.lock().unwrap().as_mut() {
                    f.flush()?;
                    std::fs::copy(p, &to)?;
                }
                win::explore(&to, true);
            }
            drop_old();
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn only_known_pages() {
    assert!(is_page("https://ui.asciilive.example/gallery.html", true));
    assert!(!is_page("https://user.asciilive.example/x/index.html", true));
    assert!(is_page("https://user.asciilive.example/x/index.html", false));
    assert!(!is_page("https://media.asciilive.example/x/index.html", false));
    assert!(!is_page("https://asciilive.example.evil.com/", false) && !is_page("http://ui.asciilive.example/", true) && !is_page("file:///c:/x", false));
    assert!(!is_page("https://evil.com?.asciilive.example/", false));
}
