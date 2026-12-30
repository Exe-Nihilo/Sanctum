//! What is on the bar and in which order. The layout is one flat list in
//! which `Edge` marks where one section ends and the next begins. A stretch
//! of nothing but spaces is empty room between sections; a space next to
//! other pieces is room inside their section.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Menu,
    Apps,
    /// Another section of app icons, by number from 1.
    Group(u8),
    /// The workspaces, by number.
    Desks,
    Title,
    Cpu,
    Memory,
    Gpu,
    Traffic,
    Tray,
    Network,
    Volume,
    Music,
    Battery,
    Clock,
    Power,
    /// Takes all the room that is left.
    Space,
    /// A small fixed space.
    Gap,
    Edge,
}
use Piece::*;

/// Extra app sections. The bar has no room for more anyway.
const GROUPS: [(Piece, &str, &str, &str); 8] = [
    (Group(1), "apps-1", "App section 1", "\u{ECAA}"),
    (Group(2), "apps-2", "App section 2", "\u{ECAA}"),
    (Group(3), "apps-3", "App section 3", "\u{ECAA}"),
    (Group(4), "apps-4", "App section 4", "\u{ECAA}"),
    (Group(5), "apps-5", "App section 5", "\u{ECAA}"),
    (Group(6), "apps-6", "App section 6", "\u{ECAA}"),
    (Group(7), "apps-7", "App section 7", "\u{ECAA}"),
    (Group(8), "apps-8", "App section 8", "\u{ECAA}"),
];

/// The first extra app section that is not on the bar yet.
pub fn free_group(l: &[Piece]) -> Option<u8> {
    (1..=GROUPS.len() as u8).find(|n| !l.contains(&Group(*n)))
}

impl Piece {
    /// Piece, name in the settings file, name for people, icon.
    pub const ALL: [(Self, &str, &str, &str); 18] = [
        (Menu, "menu", "Menu button", "\u{E71D}"),
        (Apps, "apps", "Apps", "\u{ECAA}"),
        (Desks, "workspaces", "Workspaces", "\u{E7C4}"),
        (Title, "title", "Window title", "\u{E8D2}"),
        (Cpu, "cpu", "Processor use", "\u{E950}"),
        (Memory, "memory", "Memory use", "\u{E9D9}"),
        (Gpu, "gpu", "Graphics card use", "\u{E7F4}"),
        (Traffic, "traffic", "Network speed", "\u{E8AB}"),
        (Tray, "tray", "Background apps", "\u{E70D}"),
        (Network, "network", "Network", "\u{E774}"),
        (Volume, "volume", "Volume", "\u{E767}"),
        (Music, "music", "Music", "\u{EC4F}"),
        (Battery, "battery", "Battery", "\u{E83F}"),
        (Clock, "clock", "Clock", "\u{E917}"),
        (Power, "power", "Power", "\u{E7E8}"),
        (Space, "space", "Stretching space", "\u{E9E9}"),
        (Gap, "gap", "Small space", "\u{E75D}"),
        (Edge, "|", "Section edge", "\u{E784}"),
    ];
    fn row(self) -> &'static (Self, &'static str, &'static str, &'static str) {
        Self::ALL.iter().chain(&GROUPS).find(|p| p.0 == self).unwrap_or(&Self::ALL[0])
    }
    pub fn id(self) -> &'static str {
        self.row().1
    }
    pub fn label(self) -> &'static str {
        self.row().2
    }
    pub fn glyph(self) -> &'static str {
        self.row().3
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().chain(&GROUPS).find(|p| p.1 == s).map(|p| p.0)
    }
    /// Spaces can be there more than once.
    pub fn loose(self) -> bool {
        matches!(self, Space | Gap)
    }
    /// The number of a section of app icons, 0 for the main one.
    pub fn apps(self) -> Option<u8> {
        match self {
            Apps => Some(0),
            Group(n) => Some(n),
            _ => None,
        }
    }
    pub fn perf(self)-> bool {
        matches!(self, Cpu | Memory | Gpu | Traffic)
    }
}

pub const PRESETS: [(&str, &[Piece]); 3] = [
    ("Two sections, one space", &[Menu, Desks, Apps, Edge, Space, Edge, Tray, Network, Music, Volume, Battery, Clock, Power]),
    ("Three sections, clock in the middle", &[Menu, Desks, Apps, Edge, Space, Edge, Clock, Edge, Space, Edge, Tray, Network, Music, Volume, Battery, Power]),
    ("One flat bar", &[Menu, Desks, Apps, Title, Space, Clock, Space, Tray, Network, Music, Volume, Battery, Power]),
];

/// How the sections are lined up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    /// By the spaces between them.
    Spaces,
    Left,
    Middle,
    Right,
    /// First one left, last one right, the rest evenly between.
    Spread,
}

impl Justify {
    pub const ALL: [(Self, &str, &str); 5] = [(Self::Spaces, "spaces", "one by one"), (Self::Left, "left", "left"), (Self::Middle, "middle", "middle"), (Self::Right, "right", "right"), (Self::Spread, "spread", "spread out")];
}

/// The side of the bar a section is on: 0 left, 1 middle, 2 right.
pub fn side(l: &[Piece], piece: usize) -> usize {
    let runs = runs(l);
    let outer = |r: &Range<usize>| only_space(&l[r.clone()]) && l[r.clone()].contains(&Space);
    let before = runs.iter().filter(|r| r.end <= piece).any(outer);
    let after = runs.iter().filter(|r| r.start > piece).any(outer);
    match (before, after) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => 2,
    }
}

/// Moves the whole section `piece` is in to a side, and sets the spaces so
/// that all three groups are where they say they are.
pub fn move_to(l: &[Piece], piece: usize, to: usize) -> Vec<Piece> {
    let mut groups: [Vec<&[Piece]>; 3] = Default::default();
    for r in runs(l).into_iter().filter(|r| !only_space(&l[r.clone()])) {
        let own = r.contains(&piece);
        // Coming from the left it lands first in the group, else last.
        let at = if own { to.min(2) } else { side(l, r.start) };
        groups[at].push(&l[r]);
    }
    let [a, b, c] = groups;
    let mut out = vec![];
    let mut add = |g: &[&[Piece]]| {
        for s in g {
            out.push(Edge);
            out.extend(*s);
        }
    };
    add(&a);
    if !b.is_empty() {
        add(&[&[Space]]);
        add(&b);
    }
    if !b.is_empty() || !c.is_empty() {
        add(&[&[Space]]);
    }
    add(&c);
    tidy(&out)
}

/// The stretches between edges.
pub fn runs(l: &[Piece]) -> Vec<Range<usize>> {
    let (mut v, mut start) = (vec![], 0);
    for i in 0..=l.len() {
        if i == l.len() || l[i] == Edge {
            if i > start {
                v.push(start..i);
            }
            start = i + 1;
        }
    }
    v
}

pub fn only_space(l: &[Piece]) -> bool {
    l.iter().all(|p| p.loose())
}

/// A section in which there is nothing to see right now, such as the battery on
/// a desktop or an app section whose apps are closed. It gets no box.
fn bare(l: &[Piece], widths: &[i32], r: &Range<usize>) -> bool {
    r.clone().all(|i| l[i] != Space && widths[i] == 0)
}

/// How many sections there are to see.
pub fn boxes(l: &[Piece], widths: &[i32]) -> usize {
    runs(l).iter().filter(|r| !only_space(&l[(*r).clone()]) && !bare(l, widths, r)).count()
}

/// Drops doubles and needless edges. A stretching space at the end of a
/// section would only make its box longer, so it becomes room outside.
pub fn tidy(l: &[Piece]) -> Vec<Piece> {
    let mut seen = vec![];
    let l: Vec<Piece> = l
        .iter()
        .copied()
        .filter(|p| {
            let double = seen.contains(p);
            seen.push(*p);
            p.loose() || *p == Edge || !double
        })
        .collect();
    let mut l2 = vec![];
    for r in runs(&l) {
        let part = &l[r];
        let first = part.iter().position(|p| *p != Space).unwrap_or(0);
        let last = part.iter().rposition(|p| *p != Space).map_or(part.len(), |i| i + 1);
        for piece in [&part[..first], &part[first..last], &part[last..]] {
            l2.push(Edge);
            l2.extend(piece);
        }
    }
    let l = l2;
    let mut out: Vec<Piece> = vec![];
    let mut last_loose = false;
    for r in runs(&l) {
        let part = &l[r];
        let loose = only_space(part);
        if !out.is_empty() && !(loose && last_loose) {
            out.push(Edge);
        }
        for p in part {
            // Two stretching spaces side by side do what one does.
            if !(loose && *p == Space && out.last() == Some(&Space)) {
                out.push(*p);
            }
        }
        last_loose = loose;
    }
    out
}

/// Where a dropped piece ends up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Land {
    Join,
    /// A section of its own.
    Alone,
    /// The same, in the middle of the stretching space it was dropped on.
    Middle,
}

/// Moves the piece at `from` in front of what is now at `to`.
pub fn put(l: &[Piece], from: usize, to: usize, land: Land) -> Vec<Piece> {
    let mut v = l.to_vec();
    let p = v.remove(from);
    let to = (if to > from { to - 1 } else { to }).min(v.len());
    if land == Land::Middle && !p.loose() && v.get(to) == Some(&Space) {
        v.splice(to..to, [Space, Edge, p, Edge]);
    } else if land != Land::Join && !p.loose() {
        v.splice(to..to, [Edge, p, Edge]);
    } else {
        v.insert(to, p);
    }
    tidy(&v)
}

/// Adds a hidden piece where it makes sense: next to the clock and the rest
/// of the status, or at the end.
pub fn show(l: &[Piece], p: Piece) -> Vec<Piece> {
    let near: &[Piece] = match p {
        Menu => return tidy(&[&[Menu], l].concat()),
        Music => &[Volume, Network, Clock, Power],
        Apps | Title => &[Menu, Desks, Apps],
        _ => &[Tray, Network, Volume, Clock, Power],
    };
    let mut v = l.to_vec();
    match near.iter().find_map(|n| l.iter().position(|x| x == n)) {
        Some(i) => v.insert(if matches!(p, Apps | Title) { i + 1 } else { i }, p),
        None => v.push(p),
    }
    tidy(&v)
}

/// A piece's left and right end on the bar.
pub type Span = (i32, i32);

/// Where everything goes. `widths` has one entry per piece; the ones of
/// `Space` and `Edge` don't count. Returns the pieces, then the sections.
pub fn solve(l: &[Piece], widths: &[i32], total: i32, pad: i32, gap: i32) -> (Vec<Span>, Vec<Span>) {
    let fixed = |p: Piece, w: i32| if matches!(p, Space | Edge) { 0 } else { w };
    let runs: Vec<Range<usize>> = runs(l).into_iter().filter(|r| only_space(&l[r.clone()]) || !bare(l, widths, r)).collect();
    let boxed = runs.iter().filter(|r| !only_space(&l[(*r).clone()])).count() as i32;
    let used: i32 = l.iter().zip(widths).map(|(p, w)| fixed(*p, *w)).sum::<i32>() + boxed * pad * 2 + (boxed - 1).max(0) * gap;
    let left = (total - used).max(0);
    let spaces: Vec<usize> = (0..l.len()).filter(|i| l[*i] == Space).collect();
    let n = spaces.len() as i32;
    let mut stretch: Vec<i32> = (0..n).map(|k| left / n + (k < left % n) as i32).collect();
    let run = |mut x: i32, stretch: &[i32]| {
        let (mut spans, mut boxes, mut k, mut any) = (vec![(0, 0); l.len()], vec![], 0, false);
        for r in &runs {
            let tight = only_space(&l[r.clone()]);
            if !tight {
                x += if any { gap } else { 0 };
                any = true;
            }
            let start = x;
            x += if tight { 0 } else { pad };
            for i in r.clone() {
                let w = if l[i] == Space { stretch[k] } else { widths[i] };
                k += (l[i] == Space) as usize;
                spans[i] = (x, x + w);
                x += w;
            }
            if !tight {
                x += pad;
                boxes.push((start, x));
            }
        }
        (spans, boxes)
    };
    if n == 2 {
        // What stands between two spaces goes to the middle of the screen,
        // however uneven the two sides are.
        let (s, boxes) = run(0, &stretch);
        let (a, b) = (s[spaces[0]].1, s[spaces[1]].0);
        let a = boxes.iter().map(|b| b.0).find(|x| (a..b).contains(x)).unwrap_or(a);
        let shift = (total / 2 - (a + b) / 2).clamp(-stretch[0], stretch[1]);
        stretch[0] += shift;
        stretch[1] -= shift;
    }
    run(0, &stretch)
}

/// `solve` for sections that are lined up as a whole. The spaces between
/// them don't count then, those inside them do.
pub fn arrange(l: &[Piece], widths: &[i32], total: i32, pad: i32, gap: i32, how: Justify) -> (Vec<Span>, Vec<Span>) {
    if how == Justify::Spaces {
        return solve(l, widths, total, pad, gap);
    }
    // The same pieces with other spaces, and where each came from.
    let mut v: Vec<(Piece, Option<usize>)> = vec![];
    let boxed: Vec<Range<usize>> = runs(l).into_iter().filter(|r| !only_space(&l[r.clone()]) && !bare(l, widths, r)).collect();
    let space = [(Edge, None), (Space, None), (Edge, None)];
    if matches!(how, Justify::Middle | Justify::Right) {
        v.extend(space);
    }
    for (n, r) in boxed.into_iter().enumerate() {
        if n > 0 && how == Justify::Spread {
            v.extend(space);
        }
        v.push((Edge, None));
        v.extend(r.map(|i| (l[i], Some(i))));
    }
    if how == Justify::Middle {
        v.extend(space);
    }
    let pieces: Vec<Piece> = v.iter().map(|p| p.0).collect();
    let w: Vec<i32> = v.iter().map(|p| p.1.map_or(0, |i| widths[i])).collect();
    let (found, boxes) = solve(&pieces, &w, total, pad, gap);
    let mut spans = vec![(0, 0); l.len()];
    for (span, (_, from)) in found.into_iter().zip(&v) {
        if let Some(i) = from {
            spans[*i] = span;
        }
    }
    (spans, boxes)
}

/// Where a piece dropped at `x` would go: (index for `put`, how, marker).
pub fn target(l: &[Piece], spans: &[Span], x: i32) -> Option<(usize, Land, i32)> {
    let far = |s: &Span| (s.0 - x).max(x - s.1).max(0);
    let i = (0..l.len()).filter(|i| l[*i] != Edge && spans[*i].1 > spans[*i].0).min_by_key(|i| far(&spans[*i]))?;
    let (a, b) = spans[i];
    let after = x > (a + b) / 2;
    let outer: Vec<Range<usize>> = runs(l).into_iter().filter(|r| only_space(&l[r.clone()])).collect();
    let alone = outer.iter().any(|r| r.contains(&i));
    // The middle of the only space between sections is a place as well.
    let only = outer.iter().filter(|r| l[(*r).clone()].contains(&Space)).count() == 1;
    if alone && only && l[i] == Space && (x - (a + b) / 2).abs() < (b - a) / 6 {
        return Some((i, Land::Middle, (a + b) / 2));
    }
    let land = if alone || far(&spans[i]) > 24 { Land::Alone } else { Land::Join };
    Some((i + after as usize, land, if after { b } else { a }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_keeps_sections_sensible() {
        assert_eq!(tidy(&[Edge, Menu, Edge, Edge, Space, Edge, Gap, Edge, Clock, Clock, Edge]), [Menu, Edge, Space, Gap, Edge, Clock]);
        assert_eq!(tidy(&[]), []);
        // Spaces at a section's ends move out of it, those inside it stay.
        assert_eq!(tidy(&[Power, Edge, Apps, Edge, Space, Tray, Space, Clock]), [Power, Edge, Apps, Edge, Space, Edge, Tray, Space, Clock]);
        assert_eq!(tidy(&[Space, Clock, Space]), [Space, Edge, Clock, Edge, Space]);
        for (_, p) in PRESETS {
            assert_eq!(tidy(p), p);
        }
        assert_eq!((free_group(&[Group(1), Apps, Group(3)]), Piece::parse("apps-8")), (Some(2), Some(Group(8))));
        for p in Piece::ALL {
            assert_eq!(Piece::parse(p.1), Some(p.0));
        }
    }

    #[test]
    fn pieces_move_between_sections() {
        let l = [Menu, Apps, Edge, Space, Edge, Clock, Power];
        // Power to the far left, into the first section.
        assert_eq!(put(&l, 6, 0, Land::Join), [Power, Menu, Apps, Edge, Space, Edge, Clock]);
        // Into the empty middle: a section of its own.
        assert_eq!(put(&l, 6, 3, Land::Alone), [Menu, Apps, Edge, Power, Edge, Space, Edge, Clock]);
        assert_eq!(put(&l, 6, 4, Land::Alone), [Menu, Apps, Edge, Space, Edge, Power, Edge, Clock]);
        // Nothing changes when it's dropped where it was.
        assert_eq!(put(&l, 5, 5, Land::Join), l);
        assert_eq!(put(&l, 5, 6, Land::Join), l);
        // The space moves inside a section, and the edges close up.
        assert_eq!(put(&l, 3, 1, Land::Join), [Menu, Space, Apps, Edge, Clock, Power]);
        assert_eq!(show(&l, Cpu), [Menu, Apps, Edge, Space, Edge, Cpu, Clock, Power]);
        assert_eq!(show(&l, Title), [Menu, Title, Apps, Edge, Space, Edge, Clock, Power]);
        assert_eq!(show(&[], Tray), [Tray]);
    }

    #[test]
    fn everything_fits_and_the_middle_is_the_middle() {
        let l = [Menu, Apps, Edge, Space, Edge, Clock, Edge, Space, Edge, Power];
        let w = [30, 400, 0, 0, 0, 100, 0, 0, 0, 30];
        let (s, b) = solve(&l, &w, 1920, 4, 8);
        assert_eq!(b.len(), 3);
        assert_eq!((b[0].0, b[2].1), (0, 1920));
        assert_eq!((s[5].0 + s[5].1) / 2, 960);
        // Too full: no overlap, it just runs on.
        let (s, _) = solve(&l, &w, 300, 4, 8);
        assert!(s[5].0 >= s[1].1 && s[9].0 >= s[5].1);
        // An empty section takes no room, not even that of its box.
        let l = [Menu, Edge, Group(1), Edge, Space, Edge, Clock];
        let b = solve(&l, &[30, 0, 0, 0, 0, 0, 50], 1000, 4, 8).1;
        assert_eq!(b, [(0, 38), (942, 1000)]);
        assert_eq!(boxes(&l, &[30, 0, 0, 0, 0, 0, 50]), 2);
        assert_eq!(arrange(&l, &[30, 0, 0, 0, 0, 0, 50], 1000, 4, 8, Justify::Left).1.len(), 2);
        // One space pushes the two sides apart.

        let (_, b) = solve(&PRESETS[0].1[..], &vec![30; PRESETS[0].1.len()], 1000, 4, 8);
        assert_eq!((b.len(), b[0].0, b[1].1), (2, 0, 1000));
        assert_eq!(solve(&[], &[], 100, 4, 8), (vec![], vec![]));
    }

    #[test]
    fn sections_line_up() {
        let l = [Power, Edge, Apps, Edge, Clock, Edge, Space, Edge, Tray, Volume];
        assert_eq!([0, 2, 4, 8].map(|i| side(&l, i)), [0, 0, 0, 2]);
        let m = move_to(&l, 4, 1);
        assert_eq!(m, [Power, Edge, Apps, Edge, Space, Edge, Clock, Edge, Space, Edge, Tray, Volume]);
        assert_eq!(side(&m, 6), 1);
        assert_eq!(move_to(&m, 6, 2), [Power, Edge, Apps, Edge, Space, Edge, Clock, Edge, Tray, Volume]);
        assert_eq!(move_to(&[Clock], 0, 2), [Space, Edge, Clock]);
        assert_eq!(tidy(&[Clock, Edge, Space, Space, Edge, Tray]), [Clock, Edge, Space, Edge, Tray]);
        let w = [30, 0, 300, 0, 100, 0, 0, 0, 40, 60];
        let boxes = |how| arrange(&l, &w, 1000, 5, 10, how).1;
        assert_eq!(boxes(Justify::Left), [(0, 40), (50, 360), (370, 480), (490, 600)]);
        assert_eq!(boxes(Justify::Right)[3].1, 1000);
        assert_eq!((boxes(Justify::Middle)[0].0, boxes(Justify::Middle)[3].1), (200, 800));
        let s = boxes(Justify::Spread);
        assert_eq!((s[0].0, s[3].1), (0, 1000));
        assert!((s[1].0 - s[0].1 - (s[3].0 - s[2].1)).abs() <= 1);
        let (p, b) = arrange(&l, &w, 1000, 5, 10, Justify::Spread);
        assert_eq!((p[4].0, p[4].1), (b[2].0 + 5, b[2].1 - 5));
    }

    #[test]
    fn dropping_finds_the_nearest_place() {
        let l = [Menu, Apps, Edge, Space, Edge, Clock];
        let s = [(0, 30), (30, 130), (0, 0), (140, 800), (0, 0), (810, 900)];
        assert_eq!(target(&l, &s, 10), Some((0, Land::Join, 0)));
        assert_eq!(target(&l, &s, 120), Some((2, Land::Join, 130)));
        assert_eq!(target(&l, &s, 200), Some((3, Land::Alone, 140)));
        assert_eq!(target(&l, &s, 700), Some((4, Land::Alone, 800)));
        assert_eq!(target(&l, &s, 5000), Some((6, Land::Alone, 900)));
        assert_eq!(target(&l, &s, 480), Some((3, Land::Middle, 470)));
        assert_eq!(put(&[Menu, Clock, Edge, Space, Edge, Power], 1, 3, Land::Middle), [Menu, Edge, Space, Edge, Clock, Edge, Space, Edge, Power]);
        assert_eq!(target(&[], &[], 5), None);
    }
}
