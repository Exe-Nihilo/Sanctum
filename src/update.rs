//! Notices when a new build replaces this program's file.

use crate::hidden;
use std::{
    path::PathBuf,
    process::Child,
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, PartialEq)]
pub enum News {
    None,
    /// A new build that starts without trouble.
    Ready,
    Broken,
}

/// Time and size: two quick writes can carry the same time.
type Stamp = (SystemTime, u64);

pub struct Update {
    pub file: PathBuf,
    /// The build that is running, or a newer one that turned out broken.
    known: Option<Stamp>,
    seen: Option<Stamp>,
    trial: Option<(Child, Instant)>,
}

impl Update {
    pub fn new(file: PathBuf) -> Self {
        let mut u = Self { file, known: None, seen: None, trial: None };
        u.known = u.stamp();
        u
    }

    /// The file that is there now is fine as it is.
    pub fn accept(&mut self) {
        (self.known, self.seen) = (self.stamp(), None);
    }

    fn stamp(&self) -> Option<Stamp> {
        let m = std::fs::metadata(&self.file).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    /// Call about once a second; never waits.
    pub fn look(&mut self) -> News {
        let now = self.stamp();
        if let Some((child, since)) = &mut self.trial {
            let ok = match child.try_wait() {
                Ok(Some(s)) => s.success(),
                Ok(None) if since.elapsed() < Duration::from_secs(10) => return News::None,
                _ => {
                    let _ = child.kill();
                    false
                }
            };
            self.trial = None;
            if now != self.seen {
                // Replaced again in the meantime: start over.
                return News::None;
            }
            self.known = now;
            return if ok { News::Ready } else { News::Broken };
        }
        if now.is_none() || now == self.known {
            self.seen = None;
        } else if now != self.seen {
            // Still being written, perhaps. The next look must agree.
            self.seen = now;
        } else {
            match hidden(&self.file.to_string_lossy()).arg("--check").spawn() {
                Ok(c) => self.trial = Some((c, Instant::now())),
                Err(_) => {
                    self.known = now;
                    return News::Broken;
                }
            }
        }
        News::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(u: &mut Update) -> News {
        for _ in 0..200 {
            match u.look() {
                News::None => std::thread::sleep(Duration::from_millis(20)),
                n => return n,
            }
        }
        News::None
    }

    #[test]
    fn only_working_builds_are_taken() {
        let d = std::env::temp_dir().join(format!("sanctum-update-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("shell.exe");
        let windows = PathBuf::from(std::env::var("WINDIR").unwrap()).join("System32");
        std::fs::write(&f, "old").unwrap();
        let mut u = Update::new(f.clone());
        for _ in 0..5 {
            assert_eq!(u.look(), News::None);
        }
        std::fs::write(&f, "not a program").unwrap();
        assert_eq!(settle(&mut u), News::Broken);
        assert_eq!((u.look(), u.look(), u.look()), (News::None, News::None, News::None), "reported once");
        // A program that ends well, whatever it's told.
        std::fs::remove_file(&f).unwrap();
        assert_eq!(u.look(), News::None);
        std::fs::copy(windows.join("rundll32.exe"), &f).unwrap();
        assert_eq!(settle(&mut u), News::Ready);
        std::thread::sleep(Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(&d);
    }
}
