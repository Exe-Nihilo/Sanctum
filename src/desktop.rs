//! Changes to the rest of Windows: hiding its taskbar, colouring window
//! borders, and theming File Explorer. Everything here can be undone.

use crate::{config, win::*};
use std::{fs, mem::size_of};
use theme::{Rgb, Theme, json::Json};

// ---- the Windows taskbar ----

/// Taskbars that belong to Explorer (our tray window uses the same name).
fn taskbars() -> Vec<H> {
    let me = unsafe { GetCurrentProcessId() };
    ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].iter().flat_map(|c| find_all(c)).filter(|w| pid(*w) != me).collect()
}

fn state(w: H, message: u32, lp: isize) -> usize {
    let mut d = AppBarData { size: size_of::<AppBarData>() as u32, hwnd: w, callback: 0, edge: 0, rc: Rect::default(), lp };
    // SAFETY: the struct is live for the call.
    unsafe { SHAppBarMessage(message, &mut d) }
}

/// Hides the taskbar and returns its old auto-hide state.
pub fn hide_taskbar() -> usize {
    let bars = taskbars();
    let old = state(bars.first().copied().unwrap_or(0), 4, 0);
    // Auto-hide first, or its empty space would stay reserved.
    state(bars.first().copied().unwrap_or(0), 10, 1);
    keep_hidden();
    old
}

/// Whether this window is one of Explorer's taskbars.
pub fn is_taskbar(w: H) -> bool {
    matches!(class(w).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") && pid(w) != std::process::id()
}

/// Explorer shows it again now and then, so this also runs on a timer.
pub fn keep_hidden() {
    for w in taskbars() {
        // SAFETY: works on any window handle.
        unsafe {
            if IsWindowVisible(w) != 0 {
                show_quietly(w, false);
            }
        }
    }
}

pub fn show_taskbar(old: usize) {
    let bars = taskbars();
    for w in &bars {
        // SAFETY: works on any window handle.
        unsafe { ShowWindow(*w, 5) };
    }
    state(bars.first().copied().unwrap_or(0), 10, old as isize);
}

/// Runs in a second process that waits for the shell to end, for whatever
/// reason, and then puts the taskbar and other programs' windows back.
pub fn guard(process: u32, old: Option<usize>) {
    wait_for(process, u32::MAX);
    if let Some(old) = old {
        show_taskbar(old);
    }
    plain_windows();
    plain_titles();
    solid_windows();
}

/// Explorer's main taskbar window, which also handles notification icons.
pub fn explorer_tray() -> Option<H> {
    taskbars().into_iter().find(|w| class(*w) == "Shell_TrayWnd")
}

// ---- window borders ----

fn bgr(c: Rgb) -> u32 {
    u32::from_le_bytes([c.0, c.1, c.2, 0])
}

/// Accent border on the window in use, quiet ones on the rest, and corners
/// that match the theme. One that fills its screen (`whole`) has neither.
pub fn style_window(w: H, active: bool, whole: bool, t: &Theme) {
    let border = if whole || t.border <= 0.0 { 0xFFFF_FFFE } else { bgr(if active { t.accent } else { t.line() }) };
    if !has_own_edge(w) {
        dwm(w, 34, border);
    }
    // Windows only offers square, slightly round and round.
    dwm(w, 33, if whole || t.radius < 1.0 { 1 } else if t.radius <= 5.0 { 3 } else { 2 });
}

/// Title bars in the theme's colours. Programs that draw their own bar don't
/// show it, and see-through windows of ours must not get one.
pub fn style_title(w: H, active: bool, t: &Theme) {
    if !has_own_edge(w) {
        color_title(w, bgr(t.bg), bgr(if active { t.fg } else { t.quiet() }), !t.is_light());
    }
}

/// Right-click menus of other programs. Windows draws their inside, but the
/// edge and the corners can follow the theme.
pub fn is_popup(w: H) -> bool {
    class(w) == "#32768"
}

pub fn plain_windows() {
    for w in windows().into_iter().filter(|w| is_app(*w)) {
        if !has_own_edge(w) {
            dwm(w, 34, 0xFFFF_FFFF);
        }
        dwm(w, 33, 0);
    }
}

pub fn plain_titles() {
    windows().into_iter().for_each(plain_title);
}

/// Takes back every see-through setting, also on hidden windows.
pub fn solid_windows() {
    for w in windows() {
        fade(w, 100);
    }
}

// ---- File Explorer and Windows' own colours ----

const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const DWM: &str = "Software\\Microsoft\\Windows\\DWM";
const ACCENT: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent";

/// (key, value name, type, data). Types: 1 text, 3 bytes, 4 number.
fn wanted(t: &Theme) -> Vec<(&'static str, &'static str, u32, Vec<u8>)> {
    let n = |v: u32| v.to_le_bytes().to_vec();
    let light = n(t.is_light() as u32);
    // Eight shades from light to dark; Windows picks from these.
    let (white, black) = (Rgb(255, 255, 255), Rgb(0, 0, 0));
    let shades = [t.accent.mix(white, 0.6), t.accent.mix(white, 0.4), t.accent.mix(white, 0.2), t.accent, t.accent.mix(black, 0.2), t.accent.mix(black, 0.4), t.accent.mix(black, 0.6), t.accent];
    let palette = shades.iter().flat_map(|c| [c.0, c.1, c.2, 0]).collect();
    let abgr = bgr(t.accent) | 0xFF00_0000;
    let argb = u32::from_be_bytes([0xC4, t.accent.0, t.accent.1, t.accent.2]);
    vec![
        (PERSONALIZE, "AppsUseLightTheme", 4, light.clone()),
        (PERSONALIZE, "SystemUsesLightTheme", 4, light),
        (DWM, "AccentColor", 4, n(abgr)),
        (DWM, "ColorizationColor", 4, n(argb)),
        (DWM, "ColorizationAfterglow", 4, n(argb)),
        (ACCENT, "AccentColorMenu", 4, n(abgr)),
        (ACCENT, "StartColorMenu", 4, n(bgr(shades[4]) | 0xFF00_0000)),
        (ACCENT, "AccentPalette", 3, palette),
    ]
}

fn backup_file() -> std::path::PathBuf {
    config::dir().join("windows-backup.json")
}

pub fn theme_explorer(t: &Theme) -> Result<(), String> {
    let want = wanted(t);
    // The first run writes down what was there before.
    if !backup_file().exists() {
        let old = want.iter().map(|(k, n, _, _)| {
            let (kind, data) = reg_get(k, n).map_or((Json::Null, Json::Null), |(kind, d)| ((kind as usize).into(), Json::Str(d.iter().map(|b| format!("{b:02x}")).collect())));
            theme::json::obj([("key", (*k).into()), ("name", (*n).into()), ("type", kind), ("data", data)])
        });
        theme::write(&backup_file(), &Json::Arr(old.collect()).pretty()).map_err(|e| format!("Can't save a backup, so nothing was changed: {e}"))?;
    }
    for (k, n, kind, data) in want {
        if reg_get(k, n).is_none_or(|(_, d)| d != data) && !reg_set(k, n, kind, &data) {
            return Err(format!("Windows refused to change {k}"));
        }
    }
    announce();
    Ok(())
}

pub fn restore_explorer() -> Result<(), String> {
    let Ok(text) = fs::read_to_string(backup_file()) else { return Ok(()) };
    let j = Json::parse(&text).ok_or("The backup file is damaged")?;
    for v in j.arr() {
        let (Some(k), Some(n)) = (v.get("key").str(), v.get("name").str()) else { continue };
        match (v.get("type").num(), v.get("data").str()) {
            (Some(kind), Some(d)) => {
                let bytes: Vec<u8> = (0..d.len() / 2).filter_map(|i| u8::from_str_radix(d.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
                if !reg_set(k, n, kind as u32, &bytes) {
                    return Err(format!("Windows refused to change {k}"));
                }
            }
            _ => {
                reg_del(k, n);
                reg_del_empty(k);
            }
        }
    }
    let _ = fs::remove_file(backup_file());
    announce();
    Ok(())
}

fn announce() {
    let s = wide("ImmersiveColorSet");
    let mut out = 0;
    // SAFETY: the string outlives the call, which gives up on hung windows.
    unsafe {
        SendMessageTimeoutW(0xFFFF, 0x1A, 0, s.as_ptr() as isize, 2, 200, &mut out);
    }
}

// ---- starting with Windows ----

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn autostart() -> bool {
    reg_get(RUN, "Sanctum").is_some()
}
pub fn set_autostart(on: bool) {
    if on {
        if let Ok(e) = std::env::current_exe() {
            reg_set(RUN, "Sanctum", 1, &reg_text(&format!("\"{}\"", e.display())));
        }
    } else {
        reg_del(RUN, "Sanctum");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes this user's real colours for a moment, so it only runs on request.
    #[test]
    #[ignore]
    fn explorer_theme_applies_and_undoes_itself() {
        assert!(!backup_file().exists(), "a backup exists: the theme is in use");
        let t = Theme::default();
        let read = || wanted(&t).iter().map(|w| reg_get(w.0, w.1)).collect::<Vec<_>>();
        let before = read();
        theme_explorer(&t).unwrap();
        let during = read();
        restore_explorer().unwrap();
        assert!(before != during);
        assert_eq!(read(), before);
        assert!(!backup_file().exists());
    }

    extern "system" fn plain_proc(w: H, m: u32, wp: usize, lp: isize) -> isize {
        // SAFETY: Windows' own handling.
        unsafe { DefWindowProcW(w, m, wp, lp) }
    }

    #[test]
    fn other_windows_get_their_look_back() {
        register("SanctumTest", plain_proc);
        let w = create("SanctumTest", "test", 0, crate::win::Rect::new(0, 0, 200, 100));
        let ex = || ex_style(w);
        let before = ex();
        assert!(can_fade(w) && fade(w, 80) && fade(w, 60));
        assert_ne!(ex(), before);
        assert!(can_fade(w), "ours can be changed again");
        assert!(fade(w, 100));
        assert_eq!(ex(), before);
        color_title(w, 0, 0, true);
        color_title(w, 1, 1, true);
        plain_title(w);
        // One that is see-through by itself is left alone.
        let own = create("SanctumTest", "own", 0x80000, crate::win::Rect::new(0, 0, 200, 100));
        let before = ex_style(own);
        assert!(!can_fade(own) && !fade(own, 50) && fade(own, 100));
        assert_eq!(ex_style(own), before);
        // One that has the flag but is solid keeps the flag.
        // SAFETY: our own window.
        unsafe { SetLayeredWindowAttributes(own, 0, 255, 2) };
        assert!(can_fade(own) && fade(own, 50) && !solid_but_layered(own) && fade(own, 100));
        assert!(ex_style(own) == before && solid_but_layered(own));
        // SAFETY: our own windows.
        unsafe { (DestroyWindow(w), DestroyWindow(own)) };
    }

    /// For looking at: styles a window that a script opened, for 4 seconds.
    #[test]
    #[ignore]
    fn styles_the_window_of_another_program() {
        let w: H = std::env::var("SANCTUM_TEST_WINDOW").unwrap().parse().unwrap();
        let ex = ex_style(w);
        style_title(w, true, &Theme::default());
        assert!(fade(w, 70));
        std::thread::sleep(std::time::Duration::from_secs(4));
        plain_title(w);
        assert!(fade(w, 100));
        assert_eq!(ex_style(w), ex);
    }

    #[test]
    fn the_accent_palette_has_eight_colours() {
        assert_eq!(wanted(&Theme::default()).iter().find(|w| w.1 == "AccentPalette").unwrap().3.len(), 32);
    }
}
