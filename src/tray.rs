//! Notification icons (Discord, Steam...). Programs send them to a window
//! called `Shell_TrayWnd`. We put one in front of Explorer's, take note of
//! every message and pass it on, so Explorer stays up to date as well.

use crate::{gfx::Source, win::*};

#[derive(Clone, Debug, PartialEq)]
pub struct TrayIcon {
    pub owner: H,
    id: u32,
    guid: Option<[u8; 16]>,
    callback: u32,
    version: u32,
    icon: H,
    pub tip: String,
    hidden: bool,
    /// File name of the program it belongs to.
    pub program: String,
}

impl TrayIcon {
    pub fn visible(&self) -> bool {
        !self.hidden && self.icon != 0
    }
    /// What to call it: its own words, else the program's name.
    pub fn name(&self) -> String {
        let tip = self.tip.lines().next().unwrap_or("").trim();
        if !tip.is_empty() { tip.into() } else { self.program.trim_end_matches(".exe").into() }
    }
    pub fn source(&self) -> Source {
        Source::Handle(self.icon)
    }

    /// `up` is the mouse message to report, such as WM_LBUTTONUP.
    pub fn click(&self, right: bool, double: bool) {
        let p = cursor();
        let (down, up) = if right { (0x204, 0x205) } else { (0x201, 0x202) };
        let send = |m: u32| {
            let (wp, lp) = if self.version >= 4 {
                ((p.x as u16 as usize) | (p.y as u16 as usize) << 16, (m | self.id << 16) as isize)
            } else {
                (self.id as usize, m as isize)
            };
            // SAFETY: posting to a window that may be gone is harmless.
            unsafe { SendNotifyMessageW(self.owner, self.callback, wp, lp) };
        };
        // SAFETY: lets the program bring its own menu to the front.
        unsafe { AllowSetForegroundWindow(pid(self.owner)) };
        send(if double { 0x203 } else { down });
        send(up);
        if self.version >= 3 {
            send(if right { 0x7B } else { 0x400 });
        }
    }
}

#[derive(Default)]
pub struct Tray {
    pub icons: Vec<TrayIcon>,
}

impl Tray {
    /// Handles one raw message. Returns the icon handle that is no longer
    /// used, if any. `copy` makes our own copy of a program's icon.
    pub fn message(&mut self, b: &[u8], copy: impl Fn(H) -> H) -> Vec<H> {
        let n = |at: usize| b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if b.len() < 296 || n(0) != 0x3475_3423 {
            return vec![];
        }
        let (what, owner, id, flags) = (n(4), n(12) as i32 as H, n(16), n(20));
        let guid = (flags & 0x20 != 0).then(|| b.get(944..960).and_then(|g| g.try_into().ok())).flatten();
        let at = self.icons.iter().position(|i| if guid.is_some() { i.guid == guid } else { i.owner == owner && i.id == id });
        let mut old = vec![];
        match what {
            0 | 1 => {
                let i = at.unwrap_or_else(|| {
                    let program = exe(owner).unwrap_or_default().to_lowercase();
                    let program = program.rsplit('\\').next().unwrap_or("").to_owned();
                    self.icons.push(TrayIcon { owner, id, guid, callback: 0, version: 0, icon: 0, tip: String::new(), hidden: false, program });
                    self.icons.len() - 1
                });
                let i = &mut self.icons[i];
                (i.owner, i.id) = (owner, id);
                if flags & 1 != 0 {
                    i.callback = n(24);
                }
                if flags & 2 != 0 {
                    old.push(std::mem::replace(&mut i.icon, copy(n(28) as i32 as H)));
                }
                if flags & 4 != 0 {
                    let s: Vec<u16> = b[32..288].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
                    i.tip = String::from_utf16_lossy(&s);
                }
                if flags & 8 != 0 && n(292) & 1 != 0 {
                    i.hidden = n(288) & 1 != 0;
                }
            }
            2 => old.extend(at.map(|i| self.icons.remove(i).icon)),
            4 => {
                if let Some(i) = at {
                    self.icons[i].version = n(808);
                }
            }
            _ => {}
        }
        old.retain(|i| *i != 0);
        old
    }

    pub fn shown(&self) -> impl Iterator<Item = &TrayIcon> {
        self.icons.iter().filter(|i| i.visible())
    }

    /// Drops icons of programs that ended without cleaning up.
    pub fn prune(&mut self) -> bool {
        let n = self.icons.len();
        // SAFETY: a plain query.
        self.icons.retain(|i| unsafe { IsWindow(i.owner) } != 0);
        n != self.icons.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(what: u32, id: u32, flags: u32, icon: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 964];
        let mut n = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        n(0, 0x3475_3423);
        n(4, what);
        n(12, 77);
        n(16, id);
        n(20, flags);
        n(24, 0x401);
        n(28, icon);
        n(288, 1);
        n(292, 1);
        n(808, 4);
        for (i, c) in tip.encode_utf16().enumerate() {
            b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        b
    }

    #[test]
    fn follows_icons_through_their_life() {
        let mut t = Tray::default();
        let copy = |i: H| i + 1000;
        assert!(t.message(&msg(0, 1, 7, 5, "Discord é"), copy).is_empty());
        assert_eq!((t.icons[0].tip.as_str(), t.icons[0].icon, t.icons[0].callback), ("Discord é", 1005, 0x401));
        assert_eq!(t.message(&msg(1, 1, 2, 6, ""), copy), [1005]);
        t.message(&msg(4, 1, 0, 0, ""), copy);
        assert_eq!((t.icons[0].version, t.icons[0].tip.as_str()), (4, "Discord é"));
        t.message(&msg(1, 1, 8, 0, ""), copy);
        assert_eq!(t.shown().count(), 0);
        assert_eq!(t.message(&msg(2, 1, 0, 0, ""), copy), [1006]);
        assert!(t.icons.is_empty());
        for bad in [vec![], vec![0; 300], msg(0, 1, 7, 5, "")[..200].to_vec()] {
            t.message(&bad, copy);
        }
        assert!(t.icons.is_empty());
    }
}
