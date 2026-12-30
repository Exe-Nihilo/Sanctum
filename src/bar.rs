//! The taskbar. What is on it, and where, comes from the layout.

use crate::{
    apps::Slot,
    config::{Config, Side},
    gfx::{Align, Canvas, GLYPHS, Icons, Source, look, panel},
    layout::{self, Piece, Span},
    lens::Behind,
    perf::{self, Perf},
    tray::Tray,
    win::*,
};
use std::time::Instant;
use theme::{Blur, Theme};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// Position in the layout.
    Piece(usize),
    App(usize),
    Tray(usize),
    /// A workspace, from 0.
    Desk(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub clock: String,
    pub volume: Option<(u32, bool)>,
    pub network: u8,
    /// Percent and whether it is charging. None on desktops.
    pub battery: Option<(u8, bool)>,
    pub perf: Perf,
    pub music: Music,
    pub desks: kit::desks::Desks,
}

/// Loudest reading the little bars show.
pub const LOUD: u8 = 10;

/// What the music item shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Music {
    /// What's on, for the label. Empty without a player.
    pub song: String,
    pub playing: bool,
    /// The loudness of the last moments, up to `LOUD`.
    pub levels: [u8; kit::media::BARS],
    pub percent: Option<u32>,
    pub ambience: bool,
}

/// Something being dragged: what, where the mouse is along the bar, and where
/// it would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carry {
    pub hit: Hit,
    pub at: i32,
    pub mark: Option<i32>,
}

pub struct Bar {
    pub hwnd: H,
    pub monitor: Monitor,
    pub rect: Rect,
    pub side: Side,
    canvas: Canvas,
    pub hits: Vec<(Rect, Hit)>,
    pub spans: Vec<Span>,
    pub hover: Option<Hit>,
    pub carry: Option<Carry>,
    pub drawn: String,
    pub reserved: bool,
    /// Out of the way of a full-screen program.
    pub hidden: bool,
    /// Only a thin line at the edge of the screen until the mouse gets there.
    pub folded: bool,
    /// Since when the mouse has been at the edge of a folded bar.
    pub knock: Option<Instant>,
    /// The sections the window was last cut to.
    cut: Vec<Rect>,
    /// The last shape without a full background, and its corners.
    shape: (Vec<Rect>, i32),
}

pub fn place(m: &Monitor, cfg: &Config, t: &Theme) -> Rect {
    let h = (cfg.bar_height as f32 * m.scale) as i32;
    let gap = if cfg.floating { (t.gap * m.scale) as i32 } else { 0 };
    outer(cfg.side, m.area.shrink(gap), 0, h)
}

/// The thin line that brings back a folded bar.
pub fn edge(m: &Monitor, cfg: &Config) -> Rect {
    outer(cfg.side, m.area, 0, 2)
}

/// A strip of `r` along the side that faces the edge of the screen: this far
/// from it, and this thick.
fn outer(side: Side, r: Rect, off: i32, thick: i32) -> Rect {
    match side {
        Side::Bottom => Rect { t: r.b - off - thick, b: r.b - off, ..r },
        Side::Top => Rect { t: r.t + off, b: r.t + off + thick, ..r },
        Side::Left => Rect { l: r.l + off, r: r.l + off + thick, ..r },
        Side::Right => Rect { l: r.r - off - thick, r: r.r - off, ..r },
    }
}

/// The side that faces the middle of the screen.
fn inward(side: Side) -> Side {
    match side {
        Side::Bottom => Side::Top,
        Side::Top => Side::Bottom,
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// A stretch of `r` in the direction of the bar.
fn part(side: Side, r: Rect, from: i32, len: i32) -> Rect {
    if side.upright() { Rect { t: r.t + from, b: r.t + from + len, ..r } } else { Rect { l: r.l + from, r: r.l + from + len, ..r } }
}

/// The clock of an upright bar, one word to a line. Long months are cut short.
fn stacked(clock: &str) -> Vec<String> {
    clock.split_whitespace().map(|w| if w.chars().all(char::is_alphabetic) { w.chars().take(3).collect() } else { w.into() }).collect()
}

pub struct View<'a> {
    pub cfg: &'a Config,
    pub t: &'a Theme,
    pub slots: &'a [Slot],
    pub tray: &'a Tray,
    pub status: &'a Status,
    pub active: H,
    pub title: &'a str,
}

impl View<'_> {
    /// Tray icons kept on the bar, in the order the user gave them.
    pub fn tray_icons(&self) -> Vec<usize> {
        let mut v: Vec<(usize, usize)> = self.tray.icons.iter().enumerate().filter(|(_, i)| i.visible()).filter_map(|(n, i)| Some((self.cfg.tray_on_bar.iter().position(|p| *p == i.program)?, n))).collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }

    /// The app icons of one section, 0 for the main one.
    pub fn group(&self, n: u8) -> Vec<usize> {
        (0..self.slots.len()).filter(|i| self.cfg.group(&self.slots[*i].key) == n).collect()
    }

    /// Text for the small label that explains what is under the mouse.
    pub fn label(&self, hit: Hit) -> String {
        let s = self.status;
        match hit {
            Hit::App(i) => self.slots.get(i).map_or(String::new(), |s| match s.windows.as_slice() {
                [w] if !s.away.is_empty() => format!("{}: {}, on workspace {}", s.name, title(*w), s.away[0].1 + 1),
                [] => s.name.clone(),
                [w] => {
                    let t = title(*w);
                    if t.is_empty() || t == s.name { s.name.clone() } else { format!("{}: {t}", s.name) }
                }
                v => format!("{}: {} windows", s.name, v.len()),
            }),
            Hit::Tray(i) => self.tray.icons.get(i).map_or(String::new(), |i| i.name()),
            Hit::Desk(n) => format!("Workspace {}{}", n + 1, if s.desks.now == n { ", in use" } else if s.desks.has_windows(n) { "" } else { ", empty" }),
            Hit::Piece(i) => match self.cfg.layout.get(i) {
                Some(Piece::Cpu) => format!("Processor {}%", s.perf.cpu),
                Some(Piece::Memory) => format!("Memory {}%", s.perf.memory),
                Some(Piece::Gpu) => s.perf.gpu.map_or("No graphics card counter".into(), |g| format!("Graphics card {g}%")),
                Some(Piece::Traffic) => format!("Network: {}/s down, {}/s up", perf::speed(s.perf.down), perf::speed(s.perf.up)),
                Some(Piece::Tray) => format!("Background apps: {}", self.tray.shown().count()),
                Some(Piece::Network) => ["Not connected", "Connected, no internet", "Connected"][s.network.min(2) as usize].into(),
                Some(Piece::Volume) => s.volume.map_or("No sound device".into(), |v| if v.1 { "Muted".into() } else { format!("Volume {}%", v.0) }),
                Some(Piece::Music) => match (s.music.song.as_str(), s.music.ambience) {
                    ("", false) => "Music and ambience".into(),
                    ("", true) => "Ambience is on".into(),
                    (song, _) => format!("{}{song}", if s.music.playing { "" } else { "Paused: " }),
                },
                Some(p @ (Piece::Menu | Piece::Power | Piece::Battery)) => p.label().into(),
                _ => String::new(),
            },
        }
    }
}

impl Bar {
    pub fn new(hwnd: H, monitor: Monitor, rect: Rect, side: Side) -> Self {
        Self { hwnd, monitor, rect, side, canvas: Canvas::new(rect.w(), rect.h()), hits: vec![], spans: vec![], hover: None, carry: None, drawn: String::new(), reserved: false, hidden: false, folded: false, knock: None, cut: vec![], shape: (vec![], 0) }
    }

    /// How far along the bar a point of its window is.
    pub fn along(&self, x: i32, y: i32) -> i32 {
        if self.side.upright() { y } else { x }
    }
    /// The point that far along, halfway its thickness.
    pub fn point(&self, at: i32) -> (i32, i32) {
        if self.side.upright() { (self.rect.w() / 2, at) } else { (at, self.rect.h() / 2) }
    }

    pub fn resize(&mut self, r: Rect, side: Side) {
        self.side = side;
        if (r.w(), r.h()) != (self.rect.w(), self.rect.h()) {
            self.canvas = Canvas::new(r.w(), r.h());
        }
        self.rect = r;
        self.cut.clear();
        self.drawn.clear();
    }

    pub fn repaint(&mut self) {
        self.canvas.show(self.hwnd);
    }
    pub fn behind(&mut self, b: &Behind) {
        self.canvas.behind(b);
    }

    /// Before a folded bar opens, so it never shows as one long box.
    pub fn recut(&mut self) {
        if !self.shape.0.is_empty() {
            cut(self.hwnd, &self.shape.0, self.shape.1);
            self.cut = self.shape.0.clone();
        }
    }

    pub fn blank(&mut self) {
        self.canvas.glass(None);
        self.canvas.clear();
        self.cut.clear();
        self.repaint();
    }

    pub fn draw(&mut self, v: &View, icons: &mut Icons) {
        let (t, s) = (v.t, self.monitor.scale);
        let state = format!("{:?}", (v.slots, v.status, &v.tray.icons, v.active, v.title, self.hover, self.carry, v.cfg));
        if state == self.drawn {
            return;
        }
        self.drawn = state;
        let (side, upright) = (self.side, self.side.upright());
        // From here on, `w` is how long the bar is and `h` how thick.
        let all = Rect::new(0, 0, self.rect.w(), self.rect.h());
        let (w, h) = if upright { (all.h(), all.w()) } else { (all.w(), all.h()) };
        let px = |n: f32| (n * s).round() as i32;
        let l = &v.cfg.layout;
        let strip = v.cfg.strip();
        let lens = t.blur == Blur::Glass;
        // The part of the glass that is not on this screen has no visible rim.
        let flush = |r: Rect| {
            let out = |s: Side| if v.cfg.floating || s == inward(side) { 0 } else { 60 };
            Rect { l: r.l - out(Side::Left), t: r.t - out(Side::Top), r: r.r + out(Side::Right), b: r.b + out(Side::Bottom) }
        };
        let radius = t.radius * s;
        let c = &mut self.canvas;
        c.clear();
        let line = px(t.border.min(2.0));
        if strip {
            let round = if v.cfg.floating { radius } else { 0.0 };
            if lens {
                c.glass(Some(look(t, s, vec![flush(all)], round, t.line())));
            } else {
                c.glass(None);
                c.fill(all, round, t.bg, t.opacity);
            }
            if lens {
            } else if v.cfg.floating {
                c.stroke(all, round, t.border * s, t.line());
            } else if line > 0 {
                c.fill(outer(inward(side), all, 0, line), 0.0, t.line(), 1.0);
            }
        }
        let font = t.font_size * s;
        let glyph = (t.font_size + 2.0) * s;
        let small = font * 0.85;
        // Widths fit the longest text, so nothing moves while numbers change.
        let wide = |c: &Canvas, size: f32, s: &str| c.measure(&t.font, size, s);
        let size = px(v.cfg.icon_size as f32).min(h - px(8.0));
        let step = (size + px(14.0)).max(h);
        let tray = v.tray_icons();
        let (tray_size, tray_step) = (px(16.0).max(size - px(3.0)), px(16.0).max(size - px(3.0)) + px(10.0));
        // An upright bar has little room for text: it goes under the icons, in
        // lines, and gets smaller until the longest one fits.
        let row = |size: f32| (size * 1.45).round() as i32;
        let fit = |c: &Canvas, longest: &str| font * ((h - px(6.0)) as f32 / wide(c, font, longest).max(1) as f32).min(1.0);
        let value = if upright { fit(c, "100%") } else { font };
        let under = row(value) - px(4.0);
        let clock = stacked(&v.status.clock);
        let mut widths: Vec<i32> = l
            .iter()
            .map(|p| match p {
                Piece::Menu | Piece::Network | Piece::Power => h,
                Piece::Space | Piece::Edge => 0,
                Piece::Apps | Piece::Group(_) => v.group(p.apps().unwrap_or(0)).len() as i32 * step,
                Piece::Gap => h / 2,
                Piece::Desks => v.status.desks.shown() as i32 * (h * 3 / 4),
                Piece::Title => px(260.0),
                Piece::Cpu | Piece::Memory | Piece::Gpu if upright => row(small) + row(value) + px(10.0),
                Piece::Traffic if upright => row(font) * 2 + px(8.0),
                Piece::Volume if upright => h + under,
                Piece::Music if upright => h + if v.status.music.playing && v.status.music.percent.is_some() { under } else { 0 },
                Piece::Battery if upright => v.status.battery.map_or(0, |_| h + under),
                Piece::Clock if upright => row(font) * clock.len() as i32 + px(12.0),
                Piece::Cpu | Piece::Memory | Piece::Gpu => wide(c, small, "GPU") + wide(c, font, "100%") + px(8.0),
                Piece::Traffic => wide(c, font, "\u{2193}999K \u{2191}999K") + px(12.0),
                Piece::Tray => h * 3 / 4 + tray.len() as i32 * tray_step,
                Piece::Volume => h + wide(c, font, "100%"),
                Piece::Music => h + if v.status.music.playing && v.status.music.percent.is_some() { wide(c, font, "100%") } else { 0 },
                Piece::Battery => v.status.battery.map_or(0, |_| h + wide(c, font, "100%")),
                Piece::Clock => wide(c, font, &v.status.clock) + px(16.0),
            })
            .collect();
        // A single section fills the whole bar, so it needs no box of its own.
        let count = layout::boxes(l, &widths) as i32;
        let boxes = count > 1 || !strip;
        // Glass needs a little air around it to look like glass.
        let inset = if boxes && (strip || !v.cfg.floating) { px(3.0) } else { 0 };
        // A stretch of the bar, as a box.
        let lay = |a: i32, b: i32| if upright { Rect { l: inset, t: a, r: h - inset, b } } else { Rect { l: a, t: inset, r: b, b: h - inset } };
        let round = radius.min((h - inset * 2) as f32 / 2.0);
        let pad = px(3.0) + if boxes { round as i32 / 3 } else if v.cfg.floating { radius as i32 / 3 } else { 0 };
        // Never closer to the ends of the screen than to its edge.
        let end = inset.max(px(v.cfg.end_padding as f32));
        let gap = if boxes { px(v.cfg.section_gap as f32) } else { 0 };
        // What doesn't fit is left out, from the end of the main section first.
        let mut over = widths.iter().sum::<i32>() + count * pad * 2 + (count - 1).max(0) * gap + end * 2 - w;
        let mut order: Vec<usize> = (0..l.len()).filter(|i| l[*i].apps().is_some()).collect();
        order.sort_by_key(|i| l[*i].apps());
        for i in order {
            while over > 0 && widths[i] > 0 {
                widths[i] -= step;
                over -= step;
            }
        }
        let (mut spans, mut sections) = layout::arrange(l, &widths, w - end * 2, pad, gap, v.cfg.justify);
        for x in spans.iter_mut().chain(&mut sections) {
            *x = (x.0 + end, x.1 + end);
        }
        if boxes && lens && !strip {
            c.glass(Some(look(t, s, sections.iter().map(|(a, b)| lay(*a, *b)).collect(), round, t.line())));
        } else if strip {
            // One background is enough. Neighbours are told apart by a thin
            // line, and sections with room between them need nothing.
            for n in sections.windows(2).filter(|n| n[1].0 - n[0].1 <= gap + px(2.0)) {
                let (mid, tall) = ((n[0].1 + n[1].0) / 2, h * 2 / 5);
                let (at, thin) = ((h - tall) / 2, px(1.0).max(1));
                c.fill(if upright { Rect::new(at, mid, tall, thin) } else { Rect::new(mid, at, thin, tall) }, 0.0, t.fg, 0.22);
            }
        } else {
            c.glass(None);
            for (a, b) in &sections {
                let r = lay(*a, *b);
                c.fill(r, round, t.bg, t.opacity);
                c.stroke(r, round, (t.border * s).min(2.0 * s), t.line());
            }
        }

        let mut hits: Vec<(Rect, Hit)> = vec![];
        let hover = if self.carry.is_some() { None } else { self.hover };
        let cell = |c: &Canvas, r: Rect, hit: Hit, on: bool| {
            if hover == Some(hit) || on {
                c.fill(r.shrink(px(3.0) - inset.min(px(1.0))), (t.radius * 0.5).min(8.0) * s, if lens { t.fg } else if hover == Some(hit) { t.line() } else { t.raised() }, match (lens, hover == Some(hit)) {
                    (true, true) => 0.2,
                    (true, false) => 0.12,
                    (false, true) => 0.9,
                    (false, false) => 0.8,
                });
            }
        };
        for (i, p) in l.iter().enumerate() {
            let r = lay(spans[i].0, spans[i].1);
            let long = spans[i].1 - spans[i].0;
            if long <= 0 {
                continue;
            }
            let hit = Hit::Piece(i);
            hits.push((r, hit));
            let first = part(side, r, 0, h.min(long));
            // An icon with a value next to it, or under it.
            let show = |c: &Canvas, g: &str, color, text: &str| {
                cell(c, r, hit, false);
                c.text(first, Align::Center, GLYPHS, glyph, color, g);
                if text.is_empty() {
                } else if upright {
                    c.text(Rect { t: first.b - px(8.0), b: r.b - px(2.0), ..r }, Align::Center, &t.font, value, t.fg, text);
                } else {
                    c.text(Rect { l: first.r - px(6.0), ..r }, Align::Left, &t.font, font, t.fg, text);
                }
            };
            let meter = |c: &Canvas, name: &str, used: Option<u8>| {
                cell(c, r, hit, false);
                let inner = Rect { l: r.l + px(4.0), r: r.r - px(4.0), ..r };
                let hot = used.is_some_and(|v| v >= 90);
                let (color, text) = (if hot { t.ansi[1] } else { t.fg }, used.map_or("-".into(), |v| format!("{v}%")));
                if upright {
                    let mid = r.t + px(2.0) + row(small);
                    c.text(Rect { t: r.t + px(2.0), b: mid, ..r }, Align::Center, &t.font, small, t.quiet(), name);
                    c.text(Rect { t: mid, b: mid + row(value), ..r }, Align::Center, &t.font, value, color, &text);
                } else {
                    c.text(inner, Align::Left, &t.font, small, t.quiet(), name);
                    c.text(inner, Align::Right, &t.font, font, color, &text);
                }
                let track = Rect::new(inner.l, r.b - px(4.0), inner.w(), px(2.0).max(1));
                c.fill(track, 0.0, t.line(), 1.0);
                c.fill(Rect { r: track.l + track.w() * used.unwrap_or(0) as i32 / 100, ..track }, 0.0, if hot { t.ansi[1] } else { t.accent }, 1.0);
            };
            match p {
                Piece::Menu => show(c, "\u{E71D}", t.accent, ""),
                Piece::Power => show(c, "\u{E7E8}", t.accent, ""),
                Piece::Network => {
                    let (g, color) = match v.status.network {
                        2 => ("\u{E774}", t.accent),
                        1 => ("\u{E774}", t.ansi[3]),
                        _ => ("\u{F384}", t.ansi[1]),
                    };
                    show(c, g, color, "");
                }
                Piece::Volume => {
                    let (p, muted) = v.status.volume.unwrap_or((0, true));
                    let g = if muted { "\u{E74F}" } else { ["\u{E993}", "\u{E994}", "\u{E995}"][(p as usize / 34).min(2)] };
                    show(c, g, if muted { t.quiet() } else { t.accent }, &if muted { "off".into() } else { format!("{p}%") });
                }
                Piece::Music => {
                    let m = &v.status.music;
                    let percent = m.percent.filter(|_| m.playing).map_or(String::new(), |p| format!("{p}%"));
                    let quiet = m.song.is_empty() && !m.ambience;
                    show(c, if m.playing { "" } else { "\u{EC4F}" }, if quiet { t.quiet() } else { t.accent }, &percent);
                    if m.playing {
                        // Rises and falls with the sound.
                        let (thin, between, tall) = (px(3.0).max(2), px(2.0).max(1), h * 2 / 5);
                        let n = m.levels.len() as i32;
                        let left = first.l + (first.w() - n * thin - (n - 1) * between) / 2;
                        let floor = (first.t + first.b + tall) / 2;
                        for (k, l) in m.levels.iter().enumerate() {
                            let high = (tall * *l as i32 / LOUD as i32).max(thin);
                            let bar = Rect::new(left + k as i32 * (thin + between), floor - high, thin, high);
                            c.fill(bar, thin as f32 / 2.0, t.accent, 1.0);
                        }
                    }
                }
                Piece::Battery => {
                    let (p, charging) = v.status.battery.unwrap_or_default();
                    show(c, if charging { "\u{EA93}" } else { "\u{E83F}" }, if p < 20 && !charging { t.ansi[1] } else { t.accent }, &format!("{p}%"));
                }
                Piece::Clock => {
                    cell(c, r, hit, false);
                    if upright {
                        // The size of the longest time, so it's the same all day.
                        let size = fit(c, "00:00");
                        for (n, word) in clock.iter().enumerate() {
                            c.text(part(side, r, px(6.0) + n as i32 * row(font), row(font)), Align::Center, &t.font, size, t.fg, word);
                        }
                    } else {
                        c.text(r, Align::Center, &t.font, font, t.fg, &v.status.clock);
                    }
                }
                Piece::Title if upright => c.text_down(Rect { t: r.t + px(4.0), ..r }, Align::Left, &t.font, font, t.quiet(), v.title),
                Piece::Title => c.text(Rect { l: r.l + px(4.0), ..r }, Align::Left, &t.font, font, t.quiet(), v.title),
                Piece::Cpu => meter(c, "CPU", Some(v.status.perf.cpu)),
                Piece::Memory => meter(c, "RAM", Some(v.status.perf.memory)),
                Piece::Gpu => meter(c, "GPU", v.status.perf.gpu),
                Piece::Traffic => {
                    cell(c, r, hit, false);
                    let (down, up) = (format!("\u{2193}{}", perf::speed(v.status.perf.down)), format!("\u{2191}{}", perf::speed(v.status.perf.up)));
                    if upright {
                        let size = fit(c, "\u{2193}999K");
                        c.text(part(side, r, px(4.0), row(font)), Align::Center, &t.font, size, t.fg, &down);
                        c.text(part(side, r, px(4.0) + row(font), row(font)), Align::Center, &t.font, size, t.quiet(), &up);
                    } else {
                        let half = r.w() / 2;
                        c.text(Rect { l: r.l + px(4.0), r: r.l + half, ..r }, Align::Left, &t.font, font, t.fg, &down);
                        c.text(Rect { l: r.l + half + px(2.0), ..r }, Align::Left, &t.font, font, t.quiet(), &up);
                    }
                }
                Piece::Desks => {
                    let d = v.status.desks;
                    let step = h * 3 / 4;
                    for n in 0..d.shown() {
                        let r = part(side, r, n as i32 * step, step);
                        let on = n == d.now;
                        cell(c, r, Hit::Desk(n), on);
                        // Bright with windows, quiet without.
                        c.text(r, Align::Center, &t.font, font, if on { t.accent } else if d.has_windows(n) { t.fg } else { t.quiet() }, &(n + 1).to_string());
                        if on {
                            let long = px(12.0);
                            c.fill(outer(side, part(side, r, (step - long) / 2, long), px(2.0), px(2.0).max(1)), 0.0, t.accent, 1.0);
                        }
                        hits.push((r, Hit::Desk(n)));
                    }
                }
                Piece::Tray => {
                    let button = part(side, r, 0, h * 3 / 4);
                    cell(c, button, hit, false);
                    c.text(button, Align::Center, GLYPHS, glyph * 0.75, t.accent, match side {
                        Side::Bottom => "\u{E70E}",
                        Side::Top => "\u{E70D}",
                        Side::Left => "\u{E76C}",
                        Side::Right => "\u{E76B}",
                    });
                    for (k, n) in tray.iter().enumerate() {
                        let r = part(side, r, h * 3 / 4 + k as i32 * tray_step, tray_step);
                        cell(c, r, Hit::Tray(*n), false);
                        if let Some(p) = icons.get(&v.tray.icons[*n].source(), tray_size, t) {
                            c.image(r.l + (r.w() - tray_size) / 2, r.t + (r.h() - tray_size) / 2, p, 1.0);
                        }
                        hits.push((r, Hit::Tray(*n)));
                    }
                }
                Piece::Apps | Piece::Group(_) => {
                    let shown = (long / step) as usize;
                    for (n, k) in v.group(p.apps().unwrap_or(0)).into_iter().enumerate().take(shown) {
                        let slot = &v.slots[k];
                        let r = part(side, r, n as i32 * step, step);
                        let on = slot.windows.contains(&v.active);
                        cell(c, r, Hit::App(k), on);
                        let at = (r.l + (r.w() - size) / 2, r.t + (r.h() - size) / 2);
                        let source = if icons.get(&slot.icon, size, t).is_some() { Some(slot.icon.clone()) } else { slot.windows.first().map(|w| Source::Window(*w)) };
                        match source.and_then(|s| icons.get(&s, size, t)) {
                            Some(p) => c.image(at.0, at.1, p, if slot.windows.is_empty() { 0.88 } else { 1.0 }),
                            None => c.text(r, Align::Center, GLYPHS, size as f32, t.accent, "\u{ECAA}"),
                        }
                        if !slot.windows.is_empty() {
                            // One short mark per window, a long one for the app in use,
                            // on the side of the screen's edge.
                            let n = if on { 1 } else { slot.windows.len().min(3) as i32 };
                            let mw = if on { size } else { px(4.0) };
                            let total = n * mw + (n - 1) * px(3.0);
                            for k in 0..n {
                                let one = part(side, r, (step - total) / 2 + k * (mw + px(3.0)), mw);
                                c.fill(outer(side, one, px(2.0), px(2.0).max(1)), 0.0, if on { t.accent } else { t.fg }, if on || k < slot.windows.len() as i32 - slot.away.len() as i32 { 1.0 } else { 0.4 });
                            }
                        }
                        hits.push((r, Hit::App(k)));
                    }
                }
                Piece::Space | Piece::Gap | Piece::Edge => {}
            }
        }
        if let Some(k) = self.carry {
            if let Some(r) = hits.iter().rev().find(|h| h.1 == k.hit).map(|h| h.0) {
                // What is being moved fades, and a box follows the mouse.
                c.fill(r, 0.0, t.bg, 0.5);
                let long = if upright { r.h() } else { r.w() }.min(px(160.0));
                let ghost = lay(k.at - long / 2, k.at - long / 2 + long).shrink(px(2.0));
                c.fill(ghost, round.min(8.0 * s), t.accent, 0.3);
                c.stroke(ghost, round.min(8.0 * s), s.max(1.0), t.accent);
            }
            if let Some(x) = k.mark {
                let (a, b, thin, tall) = (x - px(1.5), px(2.0), px(3.0), h - px(4.0));
                c.fill(if upright { Rect::new(b, a, tall, thin) } else { Rect::new(a, b, thin, tall) }, 0.0, t.cursor, 1.0);
            }
        }
        self.hits = hits;
        self.spans = spans;
        if !strip {
            // Only the sections exist: blur and clicks pass between them.
            let shape: Vec<Rect> = sections.iter().map(|(a, b)| lay(*a, *b)).collect();
            // The glass has smooth corners of its own.
            let round = if lens { 0 } else { round as i32 };
            if lens && self.carry.is_some() {
                // What is dragged may cross the room between sections.
                if !self.cut.is_empty() {
                    cut(self.hwnd, &[], 0);
                    self.cut.clear();
                }
            } else if shape != self.cut && self.carry.is_none() {
                cut(self.hwnd, &shape, round);
                self.cut = shape.clone();
            }
            self.shape = (shape, round);
        } else {
            self.shape.0.clear();
        }
        self.canvas.show(self.hwnd);
    }

    /// The last match is the most exact: an app instead of the app list.
    pub fn at(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.has(x, y)).map(|h| h.1)
    }

    /// Where a hit is on the screen, for menus that open next to it.
    pub fn spot(&self, hit: Hit) -> Rect {
        let r = self.hits.iter().rev().find(|h| h.1 == hit).map_or(Rect::default(), |h| h.0);
        let b = self.rect;
        if self.side.upright() { Rect::new(b.l, b.t + r.t, b.w(), r.h()) } else { Rect::new(b.l + r.l, b.t, r.w(), b.h()) }
    }

    /// The place in a row of icons closest to `at`: (position, marker).
    pub fn between(&self, of: impl Fn(Hit) -> Option<usize>, at: i32) -> Option<(usize, i32)> {
        let row: Vec<Span> = self.hits.iter().filter(|h| of(h.1).is_some()).map(|h| (self.along(h.0.l, h.0.t), self.along(h.0.r, h.0.b))).collect();
        let n = row.iter().take_while(|r| (r.0 + r.1) / 2 < at).count();
        Some((n, if n == 0 { row.first()?.0 } else { row[n - 1].1 }))
    }
}

/// Where a window of this size goes next to a part of the bar: on the inner
/// side, lined up with its middle as far as the screen allows.
pub fn beside(at: Rect, side: Side, screen: Rect, w: i32, h: i32, gap: i32) -> Rect {
    let x = (at.l + at.w() / 2 - w / 2).clamp(screen.l + gap, (screen.r - w - gap).max(screen.l + gap));
    let y = (at.t + at.h() / 2 - h / 2).clamp(screen.t + gap, (screen.b - h - gap).max(screen.t + gap));
    match side {
        Side::Bottom => Rect::new(x, at.t - gap - h, w, h),
        Side::Top => Rect::new(x, at.b + gap, w, h),
        Side::Left => Rect::new(at.r + gap, y, w, h),
        Side::Right => Rect::new(at.l - gap - w, y, w, h),
    }
}

/// The small label next to the bar.
pub struct Tip {
    pub hwnd: H,
    canvas: Canvas,
    pub text: String,
}

impl Tip {
    pub fn new(hwnd: H) -> Self {
        Self { hwnd, canvas: Canvas::new(1, 1), text: String::new() }
    }
    pub fn show(&mut self, text: &str, alert: bool, at: Rect, m: &Monitor, side: Side, t: &Theme) {
        let s = m.scale;
        let (font, pad) = (t.font_size * s, (10.0 * s) as i32);
        let w = (self.canvas.measure(&t.font, font, text) + pad * 2).min(m.area.w() * 2 / 3);
        let h = (font * 2.2) as i32;
        let gap = (t.gap * s) as i32;
        let r = beside(at, side, m.area, w, h, gap);
        let round = (t.radius * s).min(h as f32 / 2.0) as i32;
        self.canvas = Canvas::new(w, h);
        self.canvas.clear();
        let all = Rect::new(0, 0, w, h);
        panel(&mut self.canvas, t, s, if alert { t.ansi[3] } else { t.line() });
        self.canvas.text(all.shrink((4.0 * s) as i32), Align::Center, &t.font, font, if alert { t.ansi[3] } else { t.fg }, text);
        glass(self.hwnd, t.blur, round, r);
        // SAFETY: our own window. 0x50 = show, don't activate.
        unsafe { SetWindowPos(self.hwnd, TOPMOST, r.l, r.t, w, h, 0x50) };
        self.canvas.show(self.hwnd);
        self.text = text.into();
    }
    pub fn hide(&mut self) {
        if !self.text.is_empty() {
            self.text.clear();
            show_quietly(self.hwnd, false);
        }
    }
    pub fn repaint(&mut self) {
        self.canvas.show(self.hwnd);
    }
    pub fn behind(&mut self, b: &Behind) {
        self.canvas.behind(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_goes_to_each_edge() {
        let m = Monitor { handle: 0, area: Rect::new(100, 0, 1920, 1080), scale: 1.0 };
        let t = Theme::default();
        let mark = Rect::new(0, 0, 40, 40);
        for (side, bar, line, near) in [
            (Side::Bottom, Rect::new(100, 1040, 1920, 40), Rect::new(100, 1078, 1920, 2), Rect::new(10, 36, 20, 2)),
            (Side::Top, Rect::new(100, 0, 1920, 40), Rect::new(100, 0, 1920, 2), Rect::new(10, 2, 20, 2)),
            (Side::Left, Rect::new(100, 0, 40, 1080), Rect::new(100, 0, 2, 1080), Rect::new(2, 10, 2, 20)),
            (Side::Right, Rect::new(1980, 0, 40, 1080), Rect::new(2018, 0, 2, 1080), Rect::new(36, 10, 2, 20)),
        ] {
            let cfg = Config { side, bar_height: 40, ..Default::default() };
            assert_eq!((place(&m, &cfg, &t), edge(&m, &cfg)), (bar, line));
            // The marks of open windows are next to the edge of the screen.
            assert_eq!(outer(side, part(side, mark, 10, 20), 2, 2), near);
            // Menus and labels stay on the screen and never cover the bar.
            for at in [part(side, bar, 0, 30), part(side, bar, 1000, 30)] {
                let r = beside(at, side, m.area, 400, 500, 8);
                assert!(r.l >= 100 && r.t >= 0 && r.r <= 2020 && r.b <= 1080, "{side:?} {r:?}");
                assert!(r.r <= bar.l || r.l >= bar.r || r.b <= bar.t || r.t >= bar.b, "{side:?} {r:?}");
            }
        }
    }

    #[test]
    fn an_upright_clock_is_short_enough() {
        assert_eq!(stacked("Wed 30 September 2026  10:42 PM"), ["Wed", "30", "Sep", "2026", "10:42", "PM"]);
    }
}
