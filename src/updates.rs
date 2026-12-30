//! Updates of the shell itself. The `update` library in the "common" repository
//! finds and installs them, `update.rs` notices the new file and restarts.
//!
//! Without a working shell the person may have no taskbar, so after an update it
//! is the old version that starts the new one (`--trial`) and stays for a
//! moment. If the new one crashes, hangs or shows no bar, the old file goes back
//! to its place and runs again.

use crate::{Act, Item, More, Shell, Toggle, config, hidden};
use ::update::{News, State, Updates};
use kit::win::{find_all, pid, process_file};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

/// The public half of the key that signs releases. Only someone with the secret
/// half can make an update that is accepted.
const KEY: &str = "cbbb9a12a8fb7535948c70bd012d61c5e516c5e086fec77a133b096f8d12b0615688ca20a6a281230ae30f105d425ee33c0d78ec54dc16d0919eb4f033e2d68b";
/// release.ps1 looks for this in the finished program.
const VERSION: &str = concat!("Version ", env!("CARGO_PKG_VERSION"));
/// How long a new version is watched.
const TRIAL: Duration = Duration::from_secs(30);

pub fn new() -> Updates {
    let app = ::update::App { name: "sanctum".into(), version: env!("CARGO_PKG_VERSION").into(), site: "https://github.com/Exe-Nihilo/Sanctum".into(), key: KEY.into() };
    Updates::new(app, config::dir())
}

/// The file this process runs from, also after it was renamed.
fn own_file() -> Option<PathBuf> {
    process_file(std::process::id()).map(PathBuf::from)
}

/// Left by a trial that failed, for the version that is back.
fn mark() -> PathBuf {
    config::dir().join("update-failed")
}

fn bad(exe: &Path) -> PathBuf {
    exe.with_extension("exe.bad")
}

/// Puts the old version in the place of one that doesn't work.
fn put_back(exe: &Path, old: &Path) -> io::Result<()> {
    let bad = bad(exe);
    let _ = fs::remove_file(&bad);
    fs::rename(exe, &bad)?;
    fs::rename(old, exe).inspect_err(|_| drop(fs::rename(&bad, exe)))
}

/// Whether a new version runs as it should. `shows`: its bar is there and answers.
fn works(c: &mut Child, time: Duration, shows: &dyn Fn(u32) -> bool) -> bool {
    let since = Instant::now();
    let mut shown = false;
    while since.elapsed() < time {
        match c.try_wait() {
            // Quit by the person, or restarted.
            Ok(Some(s)) => return shown && s.success(),
            Ok(None) => shown |= shows(c.id()),
            Err(_) => break,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // Windows calls a window hung after five seconds; it may be busy just now.
    for _ in 0..10 {
        if shows(c.id()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = c.kill();
    let _ = c.wait();
    false
}

#[link(name = "user32")]
unsafe extern "system" {
    fn IsHungAppWindow(w: isize) -> i32;
}

fn shows_bar(process: u32) -> bool {
    // SAFETY: a plain query that works on any handle.
    find_all("SanctumBar").into_iter().any(|w| pid(w) == process && unsafe { IsHungAppWindow(w) } == 0)
}

/// `sanctum --trial <program> [its arguments]`, run by the old version.
pub fn trial(args: &[String]) {
    let (Some((exe, args)), Some(own)) = (args.split_first(), own_file()) else { return };
    let mut process = None;
    if let Ok(mut c) = Command::new(exe).args(args).spawn() {
        if works(&mut c, TRIAL, &shows_bar) {
            return;
        }
        process = Some(c.id());
    }
    if put_back(Path::new(exe), &own).is_err() {
        // Its guard has brought the Windows taskbar back.
        return;
    }
    let _ = fs::write(mark(), "");
    // That guard needs a moment, or it would show the taskbar over ours.
    std::thread::sleep(Duration::from_secs(3));
    let mut c = Command::new(exe);
    c.args(args.iter().take_while(|a| *a != "--after")).arg("--after").args(process.map(|p| p.to_string()));
    let _ = c.spawn();
}

impl Shell {
    pub fn start_updates(&mut self) {
        let mut wanted = self.cfg.look_for_updates;
        if self.updates.possible() {
            let _ = fs::remove_file(bad(&self.update.file));
            if fs::remove_file(mark()).is_ok() {
                self.say("The update didn't work here, so the version before is back");
                wanted = false;
            }
        }
        self.updates.start(wanted);
    }

    /// The shell runs for days, so it looks again now and then.
    pub fn poll_updates(&mut self) {
        if self.ticks % (4 * 60 * 60) == 0 && self.updates.state == State::None {
            self.updates.start(self.cfg.look_for_updates);
        }
        match self.updates.poll() {
            None => {}
            Some(News::Found(v)) => self.say(format!("Sanctum {v} is there. The menu installs it")),
            Some(News::Newest) => self.say("This is the newest version"),
            Some(News::Installed(v)) => self.say(format!("Sanctum {v} is installed and starts in a moment")),
            Some(News::Failed(e)) => self.say(e),
        }
    }

    /// How to start the next version: after an update by the old one, which
    /// stays until the new one works.
    pub fn successor(&self) -> Command {
        if let (State::Installed(_), Some(own)) = (&self.updates.state, own_file())
            && own != self.update.file
        {
            let mut c = hidden(&own.to_string_lossy());
            c.arg("--trial").arg(&self.update.file);
            return c;
        }
        Command::new(&self.update.file)
    }

    /// The new file doesn't even start.
    pub fn reject_update(&mut self) {
        if let (State::Installed(_), Some(own)) = (&self.updates.state, own_file()) {
            match put_back(&self.update.file, &own) {
                Ok(()) => {
                    self.update.accept();
                    self.updates.state = State::None;
                    self.say("The update doesn't start here, so this version stays");
                }
                Err(e) => self.say(format!("The update doesn't start, and this version can't be put back: {e}")),
            }
        } else {
            self.say("The new build doesn't start, so this version stays");
        }
    }

    pub fn update_now(&mut self) {
        match self.updates.state {
            State::None => {
                self.say("Looking for updates...");
                self.updates.look(true);
            }
            State::Found(_) => {
                // The restart waits while a menu is open.
                self.close_menu();
                self.say("Downloading the update...");
                self.updates.install();
            }
            _ => {}
        }
    }

    /// For the front page, while there is something to install.
    pub fn update_card(&self) -> Option<Item> {
        let State::Found(r) = &self.updates.state else { return None };
        Some(Item::new("\u{E896}", &format!("Update to {}", r.version), "", Act::Update).with(More::Card))
    }

    /// For the settings; nothing in a shell that was built here.
    pub fn update_items(&self) -> Vec<Item> {
        if !self.updates.possible() {
            return vec![];
        }
        let now = match &self.updates.state {
            State::None => "Look for updates".into(),
            State::Looking => "Looking for updates...".into(),
            State::Found(r) => format!("Update to {}", r.version),
            State::Installing(r) => format!("Installing {}...", r.version),
            State::Installed(v) => format!("{v} starts in a moment"),
        };
        vec![Item::new("\u{E896}", &now, VERSION, Act::Update), Item::new("\u{E787}", "Look for updates once a day", "", Act::Toggle(Toggle::LookDaily)).with(More::Switch(self.cfg.look_for_updates))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_version_comes_back() {
        let d = std::env::temp_dir().join(format!("sanctum-back-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let (exe, old) = (d.join("sanctum.exe"), d.join("sanctum.exe.old0"));
        fs::write(&exe, "broken").unwrap();
        assert!(put_back(&exe, &old).is_err(), "there is no old one");
        assert_eq!(fs::read_to_string(&exe).unwrap(), "broken");
        fs::write(&old, "good").unwrap();
        put_back(&exe, &old).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "good");
        assert!(!old.exists() && bad(&exe).ends_with("sanctum.exe.bad") && bad(&exe).exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_a_shell_that_stays_works() {
        let run = |s: &str| hidden("cmd.exe").args(["/c", s]).spawn().unwrap();
        let short = Duration::from_secs(4);
        assert!(!works(&mut run("exit 3"), short, &|_| true), "a crash");
        assert!(!works(&mut run("exit 0"), short, &|_| false), "ends without a bar");
        // Quit by the person a second later.
        assert!(works(&mut run("ping -n 2 127.0.0.1 >nul"), short, &|_| true));
        let mut c = hidden("ping.exe").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        assert!(works(&mut c, Duration::from_millis(500), &|_| true) && c.try_wait().unwrap().is_none(), "left alone");
        assert!(!works(&mut c, Duration::from_millis(500), &|_| false) && c.try_wait().unwrap().is_some(), "no bar: it is ended");
    }
}
