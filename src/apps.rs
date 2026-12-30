//! Apps: the Start menu list, pinned apps and running windows.

use crate::{
    config::Pin,
    gfx::Source,
    win::{self, H},
};
use std::collections::HashMap;

/// One icon on the bar: a pinned app, its windows, or both.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub key: String,
    pub name: String,
    pub open: String,
    pub pinned: bool,
    pub windows: Vec<H>,
    /// Those of them on another workspace, and which.
    pub away: Vec<(H, usize)>,
    pub icon: Source,
}

pub fn file_name(path: &str) -> String {
    let n = path.rsplit(['\\', '/']).next().unwrap_or(path);
    n.rsplit_once('.').map_or(n, |x| x.0).to_owned()
}

/// Store apps live in a folder with their version in its name. Without it, an
/// app is still the same one after an update.
pub fn stable(key: &str) -> String {
    let Some((before, rest)) = key.split_once("\\windowsapps\\") else { return key.to_owned() };
    let (folder, file) = rest.split_once('\\').unwrap_or((rest, ""));
    match (folder.split_once('_'), folder.rsplit_once('_')) {
        (Some((name, _)), Some((_, maker))) => format!("{before}\\windowsapps\\{name}_{maker}\\{file}"),
        _ => key.to_owned(),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Copies what is pinned to the Windows taskbar, once.
pub fn windows_pins() -> Vec<Pin> {
    let dir = std::env::var("APPDATA").unwrap_or_default() + "\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar";
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "lnk")).collect();
    files.sort();
    files
        .iter()
        .map(|p| {
            let open = p.to_string_lossy().into_owned();
            let (target, id) = win::link_target(&open);
            let mut key = target.or(id).unwrap_or_default().to_lowercase();
            if key == "microsoft.windows.explorer" {
                key = explorer();
            }
            Pin { name: file_name(&open), open, key }
        })
        .collect()
}

fn explorer() -> String {
    std::env::var("WINDIR").unwrap_or("C:\\Windows".into()).to_lowercase() + "\\explorer.exe"
}

/// Keys only need to be worked out once per window.
#[derive(Default)]
pub struct Windows {
    known: HashMap<H, (String, Source)>,
    /// The bar keeps the order in which windows appeared.
    order: Vec<H>,
}

impl Slot {
    /// The window a click goes to. None = the app's only one is in use, so it
    /// goes down. What is on this workspace comes before the others.
    pub fn next(&self, active: H) -> Option<H> {
        let away = |w: &H| self.away.iter().any(|a| a.0 == *w);
        match self.windows.iter().position(|w| *w == active && !away(w)) {
            Some(_) if self.windows.len() == 1 => None,
            Some(at) => Some(self.windows[(at + 1) % self.windows.len()]),
            None => self.windows.iter().rfind(|w| !away(w)).or(self.windows.last()).copied(),
        }
    }
}

impl Windows {
    /// `away` are windows on other workspaces, which Windows hides.
    pub fn slots(&mut self, pins: &[Pin], away: &[(H, usize)]) -> Vec<Slot> {
        let now: Vec<H> = win::windows().into_iter().filter(|w| win::is_app_window(*w) || (away.iter().any(|a| a.0 == *w) && win::is_app(*w))).collect();
        self.order.retain(|w| now.contains(w));
        self.known.retain(|w, _| now.contains(w));
        for w in now.iter().rev() {
            if !self.order.contains(w) {
                self.order.push(*w);
            }
        }
        let list: Vec<(H, String, Source)> = self
            .order
            .iter()
            .map(|w| {
                let (k, s) = self.known.entry(*w).or_insert_with(|| identify(*w));
                (*w, k.clone(), s.clone())
            })
            .collect();
        let mut v = group(pins, list, win::title);
        for s in &mut v {
            s.away = away.iter().filter(|a| s.windows.contains(&a.0) && !win::is_app_window(a.0)).copied().collect();
        }
        v
    }
}

/// Our own programs keep running from a renamed file when a new build takes
/// their place (see build.ps1). They are still the same app.
fn renamed(exe: &str) -> Option<String> {
    let (name, time) = exe.strip_suffix(".exe")?.rsplit_once("-old-")?;
    (time.len() == 6 && time.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{name}.exe"))
}

fn identify(w: H) -> (String, Source) {
    // A program whose file was deleted while it runs has a made-up path.
    let exe = win::exe(w).filter(|e| !e.to_lowercase().contains("\\$extend\\$deleted\\")).unwrap_or_default();
    let exe = renamed(&exe).filter(|e| std::path::Path::new(e).is_file()).unwrap_or(exe);
    // Store apps all share one host program, so their app id tells them apart.
    if exe.to_lowercase().ends_with("\\applicationframehost.exe")
        && let Some(id) = win::window_app_id(w)
    {
        return (id.to_lowercase(), Source::File(format!("shell:AppsFolder\\{id}")));
    }
    if exe.is_empty() { (format!("window {w}"), Source::Window(w)) } else { (stable(&exe.to_lowercase()), Source::File(exe)) }
}

/// Steam, Epic and others show windows from a helper program in a folder below
/// the main one. Games installed in there are not helpers.
fn helper_of(main: &str, other: &str) -> bool {
    let Some((dir, _)) = main.rsplit_once('\\') else { return false };
    dir.matches('\\').count() >= 2 && !dir.starts_with(&explorer().replace("\\explorer.exe", "")) && other.strip_prefix(dir).is_some_and(|rest| rest.starts_with('\\') && !rest.contains("\\steamapps\\"))
}

fn group(pins: &[Pin], windows: Vec<(H, String, Source)>, title: impl Fn(H) -> String) -> Vec<Slot> {
    let mut v: Vec<Slot> = pins.iter().map(|p| Slot { key: p.key.clone(), name: p.name.clone(), open: p.open.clone(), pinned: true, windows: vec![], away: vec![], icon: Source::File(p.open.clone()) }).collect();
    for (w, key, icon) in windows {
        // Some shortcuts start a launcher next to the real program
        // (Discord's Update.exe), so the program's name counts as well.
        let name = file_name(&key).to_lowercase();
        let found = v.iter().position(|s| s.key == key).or_else(|| v.iter().position(|s| s.pinned && !name.is_empty() && s.name.to_lowercase() == name)).or_else(|| v.iter().position(|s| s.pinned && helper_of(&s.key, &key)));
        match found {
            Some(i) => {
                v[i].windows.push(w);
                if v[i].pinned {
                    v[i].icon = icon;
                }
            }
            None => {
                let open = if let Source::File(f) = &icon { f.clone() } else { String::new() };
                let name = if open.starts_with("shell:") || open.is_empty() { title(w) } else { capital(&file_name(&open)) };
                v.push(Slot { key, name, open, pinned: false, windows: vec![w], away: vec![], icon });
            }
        }
    }
    v
}

/// How well `text` matches what was typed. Higher is better.
pub fn score(typed: &str, text: &str) -> Option<i32> {
    let (q, t) = (typed.trim().to_lowercase(), text.to_lowercase());
    if q.is_empty() {
        return Some(0);
    }
    let short = -(t.chars().count() as i32).min(60);
    if t == q {
        return Some(2000);
    }
    if t.starts_with(&q) {
        return Some(1000 + short);
    }
    if let Some(i) = t.find(&q) {
        let word = t[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        return Some(if word { 800 } else { 500 } + short);
    }
    // All letters in order: "vsc" finds "Visual Studio Code".
    let (mut points, mut last_hit, mut prev) = (0, false, ' ');
    let mut want = q.chars().filter(|c| !c.is_whitespace()).peekable();
    for c in t.chars() {
        if want.peek() == Some(&c) {
            want.next();
            points += if !prev.is_alphanumeric() { 30 } else if last_hit { 10 } else { 0 };
            last_hit = true;
        } else {
            last_hit = false;
        }
        prev = c;
    }
    let n = q.chars().count() as i32;
    (want.peek().is_none() && points >= n * 15).then_some(100 + points + short)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaced_programs_are_still_themselves() {
        assert_eq!(renamed("C:\\a\\satchel-old-203132.exe").as_deref(), Some("C:\\a\\satchel.exe"));
        assert_eq!((renamed("C:\\a\\satchel.exe"), renamed("C:\\a\\my-old-game.exe")), (None, None));
    }

    #[test]
    fn a_click_finds_windows_on_other_workspaces() {
        let s = |windows: &[H], away: &[H]| Slot { key: String::new(), name: String::new(), open: String::new(), pinned: false, windows: windows.to_vec(), away: away.iter().map(|w| (*w, 2)).collect(), icon: Source::Window(0) };
        assert_eq!(s(&[1], &[]).next(1), None, "goes down");
        assert_eq!(s(&[1], &[1]).next(9), Some(1));
        assert_eq!(s(&[1], &[1]).next(1), Some(1), "in use a moment ago, on the workspace just left");
        assert_eq!(s(&[1, 2, 3], &[3]).next(9), Some(2), "this workspace first");
        assert_eq!([s(&[1, 2, 3], &[3]).next(1), s(&[1, 2, 3], &[3]).next(2), s(&[1, 2, 3], &[1, 2]).next(3)], [Some(2), Some(3), Some(1)], "then all of them in turn");
    }

    #[test]
    fn best_match_comes_first() {
        let best = |q: &str, v: &[&'static str]| v.iter().filter_map(|t| Some((score(q, t)?, *t))).max().map(|x| x.1);
        let apps = ["Discord", "Disk Cleanup", "Visual Studio Code", "Visual Studio 2022", "Rider", "Epic Games Launcher", "Registry Editor"];
        assert_eq!(best("dis", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("rider", &apps), Some("Rider"));
        assert_eq!(best("games", &apps), Some("Epic Games Launcher"));
        assert_eq!(best("zzz", &apps), None);
        assert_eq!(score("", "x"), Some(0));
    }

    #[test]
    fn windows_join_their_pin() {
        let pin = |n: &str, k: &str| Pin { name: n.into(), open: format!("{n}.lnk"), key: k.into() };
        let pins = [pin("Brave", "c:\\brave.exe"), pin("Discord", "c:\\app\\update.exe")];
        let f = |s: &str| Source::File(s.into());
        let v = group(&pins, vec![(1, "c:\\brave.exe".into(), f("a")), (2, "c:\\app\\1.2\\discord.exe".into(), f("b")), (3, "c:\\x\\note.exe".into(), f("c:\\x\\Note.exe")), (4, "c:\\brave.exe".into(), f("a"))], |_| "t".into());
        assert_eq!(v.iter().map(|s| s.windows.clone()).collect::<Vec<_>>(), [vec![1, 4], vec![2], vec![3]]);
        let steam = "c:\\program files\\steam\\steam.exe";
        assert!(helper_of(steam, "c:\\program files\\steam\\bin\\cef\\steamwebhelper.exe"));
        assert!(!helper_of(steam, "c:\\program files\\steam\\steamapps\\common\\game\\game.exe"));
        assert!(!helper_of("c:\\windows\\explorer.exe", "c:\\windows\\system32\\notepad.exe"));
        assert_eq!(stable("c:\\program files\\windowsapps\\claude_20.3155.2.0_x64__pzs8\\app\\claude.exe"), "c:\\program files\\windowsapps\\claude_pzs8\\app\\claude.exe");
        assert_eq!(stable(&stable("c:\\windowsapps\\a_1_b\\c.exe")), "c:\\windowsapps\\a_b\\c.exe");
        assert_eq!(stable("c:\\brave.exe"), "c:\\brave.exe");
        assert_eq!((v[2].name.as_str(), v[2].pinned), ("Note", false));
    }
}
