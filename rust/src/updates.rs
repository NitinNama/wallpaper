//! Looks for a new version on GitHub: one ordinary request that says nothing about the user. Drafts and previews do not count.
//!
//! Only releases that contain this native version are offered (files named `AsciiLive-native-…`), so it never replaces itself
//! with the version that needs .NET.

use crate::app::{self, App};
use crate::{loc, net, win};
use serde_json::Value;
use std::path::PathBuf;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Controls::*;
use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, s, w};

const REPO: &str = "samet04/AsciiLive";
const ZIP: &str = "asciilive-native-win-x64.zip";
const SETUP: &str = "asciilive-native-setup-win-x64.exe";

#[derive(Default)]
pub struct State {
    busy: bool,
    /// "Later": not asked again until the next start
    snoozed: Option<String>,
}

type Version = [u32; 3];
struct Release {
    version: Version,
    tag: String,
    page: String,
    notes: String,
    zip: Option<String>,
    setup: Option<Setup>,
}
struct Setup {
    url: String,
    sha256: String,
    size: u64,
}

/// `v1.2.0-beta` becomes 1.2.0
fn parse(tag: &str) -> Option<Version> {
    let t = tag.trim().trim_start_matches(['v', 'V']);
    let mut out = [0; 3];
    for (o, p) in out.iter_mut().zip(t.split(['-', '+', ' ']).next()?.split('.')) {
        *o = p.parse().ok()?;
    }
    Some(out)
}
fn show(v: Version) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

fn latest() -> Result<Option<Release>, String> {
    let (status, body) = net::get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), 4 << 20)?;
    match status {
        200 => Ok(read(&serde_json::from_slice(&body).map_err(|e| e.to_string())?)),
        404 => Ok(None),
        s => Err(format!("status {s}")),
    }
}
fn read(v: &Value) -> Option<Release> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let tag = text(&v["tag_name"]);
    let find = |name: &str| v["assets"].as_array()?.iter().find(|a| text(&a["name"]).to_lowercase() == name);
    let zip = find(ZIP).map(|a| text(&a["browser_download_url"]));
    let setup = find(SETUP).and_then(|a| Some(Setup { url: text(&a["browser_download_url"]), sha256: a["digest"].as_str()?.strip_prefix("sha256:")?.into(), size: a["size"].as_u64()? }));
    if zip.is_none() && setup.is_none() {
        return None;
    }
    Some(Release { version: parse(&tag)?, tag, page: text(&v["html_url"]), notes: text(&v["body"]).trim().into(), zip, setup })
}

/// `manual`: also says that there is nothing new, and asks again about a skipped version
pub fn check(a: &mut App, manual: bool) {
    if std::mem::replace(&mut a.updates.busy, true) {
        return;
    }
    std::thread::spawn(move || {
        let r = latest();
        app::later(move |a| {
            a.updates.busy = false;
            let own = parse(env!("CARGO_PKG_VERSION")).unwrap_or_default();
            match r {
                Err(e) => {
                    crate::log(&format!("updates: {e}"));
                    if manual {
                        a.notify(&loc::get("updateFailed"));
                    }
                }
                Ok(Some(r)) if r.version > own => {
                    let known = a.settings.skipped_version.as_deref() == Some(&r.tag) || a.updates.snoozed.as_deref() == Some(&r.tag);
                    if manual || !known {
                        a.updates.busy = true;
                        app::free(move || ask(r, own));
                    }
                }
                Ok(_) if manual => a.notify(&loc::fill("upToDate", &[&show(own)])),
                Ok(_) => {}
            }
        });
    });
}

const DOWNLOAD: i32 = 101;
const SKIP: i32 = 102;
const LATER: i32 = 103;

fn ask(r: Release, own: Version) {
    let own_update = installed() && r.setup.is_some();
    let answer = dialog(
        &loc::get("updateTitle"),
        &loc::fill("updateText", &[&show(r.version), &show(own)]),
        &r.notes,
        &[(DOWNLOAD, loc::get(if own_update { "updateNow" } else { "updateDownload" })), (SKIP, loc::get("updateSkip")), (LATER, loc::get("updateLater"))],
    );
    app::later(move |a| {
        a.updates.busy = false;
        match answer {
            DOWNLOAD => {
                if own_update {
                    match install(&r) {
                        Ok(()) => return,
                        Err(e) => crate::log(&format!("update: {e}")), // then through the browser
                    }
                }
                let url = r.setup.map(|s| s.url).filter(|_| installed()).or(r.zip).unwrap_or(r.page);
                win::open(&safe(&url));
            }
            SKIP => {
                a.settings.skipped_version = Some(r.tag);
                a.settings.save();
            }
            _ => a.updates.snoozed = Some(r.tag),
        }
    });
}

/// Only pages of the project are opened, whatever the answer says.
fn safe(url: &str) -> String {
    let own = format!("https://github.com/{REPO}/");
    if url.to_lowercase().starts_with(&own.to_lowercase()) { url.into() } else { own + "releases/latest" }
}

/// The installer leaves its Uninstall.exe next to the program.
fn installed() -> bool {
    crate::exe_dir().join("Uninstall.exe").is_file()
}
fn update_dir() -> PathBuf {
    std::env::temp_dir().join("AsciiLive-Update")
}
/// Starts a copy of Uninstall.exe, which is the same program as the installer. It loads the update, checks it, ends AsciiLive,
/// replaces the files and starts it again.
fn install(r: &Release) -> std::io::Result<()> {
    let setup = r.setup.as_ref().ok_or(std::io::ErrorKind::NotFound)?;
    clean_up();
    let dir = update_dir().join(format!("{:08x}", app::random(u32::MAX)));
    std::fs::create_dir_all(&dir)?;
    let exe = dir.join("AsciiLiveUpdate.exe");
    std::fs::copy(crate::exe_dir().join("Uninstall.exe"), &exe)?;
    std::process::Command::new(&exe)
        .current_dir(&dir)
        .args(["/update", "--url", &setup.url, "--sha256", &setup.sha256, "--size", &setup.size.to_string(), "--version", &show(r.version), "--dir"])
        .arg(crate::exe_dir())
        .args(["--lang", loc::lang()])
        .spawn()
        .map(drop)
}
/// Leftovers of earlier updates
pub fn clean_up() {
    for d in std::fs::read_dir(update_dir()).into_iter().flatten().flatten() {
        _ = std::fs::remove_dir_all(d.path());
    }
}

/// A dialog of Windows with own buttons. Must run in a `free` task.
fn dialog(title: &str, text: &str, more: &str, buttons: &[(i32, String)]) -> i32 {
    type Show = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
    let labels: Vec<HSTRING> = buttons.iter().map(|b| HSTRING::from(&b.1)).collect();
    let list: Vec<TASKDIALOG_BUTTON> = buttons.iter().zip(&labels).map(|(b, l)| TASKDIALOG_BUTTON { nButtonID: b.0, pszButtonText: PCWSTR(l.as_ptr()) }).collect();
    // Long notes would make the dialog higher than the screen
    let more: String = more.lines().take(24).collect::<Vec<_>>().join("\n").chars().take(2000).collect();
    let (title, text, more, notes) = (HSTRING::from(title), HSTRING::from(text), HSTRING::from(more), HSTRING::from(loc::get("updateNotes")));
    let mut c = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: crate::system::owner().unwrap_or_default(),
        hInstance: app::instance(),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW | TDF_SIZE_TO_CONTENT,
        pszWindowTitle: w!("AsciiLive"),
        pszMainInstruction: PCWSTR(title.as_ptr()),
        pszContent: PCWSTR(text.as_ptr()),
        cButtons: list.len() as u32,
        pButtons: list.as_ptr(),
        nDefaultButton: buttons[0].0,
        ..Default::default()
    };
    c.Anonymous1.pszMainIcon = PCWSTR(1 as _); // the icon of the program
    if !more.is_empty() {
        c.pszExpandedInformation = PCWSTR(more.as_ptr());
        c.pszExpandedControlText = PCWSTR(notes.as_ptr());
        c.pszCollapsedControlText = PCWSTR(notes.as_ptr());
    }
    let mut answer = 0;
    unsafe {
        // Not a fixed import: only version 6 of the library has it, and that needs the manifest of the program
        if let Some(f) = LoadLibraryW(w!("comctl32.dll")).ok().and_then(|l| GetProcAddress(l, s!("TaskDialogIndirect"))) {
            _ = std::mem::transmute::<unsafe extern "system" fn() -> isize, Show>(f)(&c, &mut answer, std::ptr::null_mut(), std::ptr::null_mut());
        }
    }
    answer
}

#[cfg(test)]
#[test]
fn reads_releases() {
    assert_eq!(parse("v1.8.1"), Some([1, 8, 1]));
    assert_eq!(parse("2.0-beta"), Some([2, 0, 0]));
    assert_eq!(parse("next"), None);
    let mut v = serde_json::json!({"tag_name": "v9.0", "html_url": "https://github.com/samet04/AsciiLive/releases/tag/v9.0", "body": " new ",
        "assets": [{"name": "AsciiLive-win-x64.zip", "browser_download_url": "x"}]});
    assert!(read(&v).is_none(), "a release without this version");
    v["assets"][0]["name"] = "AsciiLive-native-win-x64.zip".into();
    let r = read(&v).unwrap();
    assert_eq!((r.version, r.notes.as_str(), r.zip.as_deref()), ([9, 0, 0], "new", Some("x")));
    assert_eq!(safe("https://evil.example/x.exe"), "https://github.com/samet04/AsciiLive/releases/latest");
    assert_eq!(safe("https://github.com/samet04/AsciiLive.evil/"), "https://github.com/samet04/AsciiLive/releases/latest");
}
