//! The Win+Enter menu: type to find apps, or walk through pages.

use crate::{
    gfx::{Align, Canvas, GLYPHS, Icons, Source, panel, resize, rounded},
    win::*,
};
use crate::{
    bar::beside,
    config::{Bind, Role, Side},
    layout::Piece,
};
use kit::media::Cover;
use theme::{Rgb, Slot, Theme};

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Root,
    Apps,
    Theme,
    Look,
    Settings,
    Power,
    Windows,
    Sure(Power),
    Slot(String),
    /// Choosing the line icon of an app.
    /// Workspaces to take an app's windows to.
    TakeTo(String),
    Symbols(String),
    Bar,
    Arrange,
    Tray,
    Volume,
    /// What is playing, with its controls.
    Music,
    /// Background sounds.
    Ambience,
    Network,
    /// This many months from now.
    Calendar(i32),
    /// Volume of single apps, in a window that stays open.
    Mixer,
    /// One piece of the bar, by its place in the layout.
    Piece(usize),
    Keys,
    Defaults,
    /// Choosing the app for a role.
    Pick(Role),
    /// The colours and values of the theme in use, and one of its colours.
    Edit,
    Shade(Slot),
    Fonts,
    Rename,
}

/// The tabs of the settings: page, icon, name.
pub const TABS: [(Page, &str, &str); 8] = [
    (Page::Settings, "\u{E713}", "General"),
    (Page::Theme, "\u{E790}", "Themes"),
    (Page::Look, "\u{E771}", "Look"),
    (Page::Bar, "\u{E90E}", "Bar"),
    (Page::Arrange, "\u{E8AB}", "Arrange"),
    (Page::Keys, "\u{E765}", "Keybinds"),
    (Page::Defaults, "\u{E7B5}", "Default apps"),
    (Page::Windows, "\u{E7F8}", "Windows"),
];

impl Page {
    /// The tab of the settings this page is, or belongs to.
    pub fn tab(&self) -> Option<usize> {
        let p = match self {
            Self::Pick(_) => &Self::Defaults,
            Self::Piece(_) => &Self::Arrange,
            Self::Edit | Self::Shade(_) | Self::Fonts | Self::Rename => &Self::Theme,
            p => p,
        };
        TABS.iter().position(|t| t.0 == *p)
    }
    /// One level below a tab.
    pub fn below(&self) -> bool {
        matches!(self, Self::Pick(_) | Self::Piece(_) | Self::Edit | Self::Shade(_) | Self::Fonts | Self::Rename)
    }
    fn title(&self) -> &str {
        match self {
            Self::Root => "Search apps and settings",
            Self::Apps => "Apps",
            Self::Theme => "Theme",
            Self::Look => "Look",
            Self::Settings => "Settings",
            Self::Power => "Power",
            Self::Windows => "Windows settings",
            Self::Sure(_) => "Are you sure?",
            Self::Slot(_) => "Windows of this app",
            Self::Symbols(_) => "Search symbols",
            Self::TakeTo(_) => "Which workspace?",
            Self::Bar => "Bar settings",
            Self::Arrange => "Arrange the bar",
            Self::Tray => "Background apps",
            Self::Volume => "Volume",
            Self::Music => "Music",
            Self::Ambience => "Ambience",
            Self::Network => "Network",
            Self::Calendar(_) => "Calendar",
            Self::Mixer => "Volume of each app",
            Self::Piece(_) => "This part of the bar",
            Self::Keys => "Keybinds",
            Self::Defaults => "Default apps",
            Self::Pick(r) => r.label(),
            Self::Edit => "Edit this theme",
            Self::Shade(_) => "Type or paste a colour code",
            Self::Fonts => "Search fonts",
            Self::Rename => "Type a name",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Radius,
    Border,
    Gap,
    Opacity,
    WindowOpacity,
    Unfocused,
    Blur,
    Icons,
    FontSize,
    /// Parts of the colour that is being changed.
    Hue,
    Saturation,
    Brightness,
    BarHeight,
    IconSize,
    Volume,
    Mic,
    /// Volume of one app, by its place in the list.
    AppVolume(usize),
    /// Place in the song, from 0 to 1.
    Seek,
    /// Volume of the program that plays.
    Player,
    /// Volume of all background sounds, and of one.
    Ambience,
    Sound(usize),
    /// How solid the windows are of the app whose menu is open.
    AppOpacity,
    /// How solid windows are that aren't in use.
    Rest,
    Month,
    IconStyle,
    SectionGap,
    EndPadding,
    /// How long the mouse waits at the edge before a hidden bar opens.
    OpenDelay,
    Backdrop,
    Justify,
    /// The edge of the screen the bar is at.
    Position,
    /// What the Windows key does alone.
    Alone,
    /// Which side of the bar the section of a piece is on.
    Side(usize),
    /// Moves a piece of the bar left or right.
    Move(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Toggle {
    AutoHide,
    LongDate,
    Mute,
    MuteMic,
    Show(Piece),
    Floating,
    AllMonitors,
    Clock24,
    /// White parts of icons are see-through.
    CutWhite,
    ReplaceTaskbar,
    ThemeWindows,
    ThemeTitles,
    ThemeExplorer,
    /// Whether the app whose menu is open fades when it's not in use.
    Fades,
    Autostart,
    LookDaily,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Only shows something.
    None,
    Copy(String),
    Output(String),
    /// Opens or closes the list of outputs.
    Outputs,
    MuteApp(usize),
    MutePlayer,
    Media(kit::media::Do),
    /// Turns all background sounds off or on, or one of them.
    Ambience,
    Sound(usize),
    Mixer,
    JoinWifi(String),
    LeaveWifi,
    Today,
    Go(Page),
    App(String),
    Open(String, String),
    Theme(String),
    CopyTheme,
    /// Uses a theme and opens its editor.
    EditTheme(String),
    /// Gives the colour whose page is open this value.
    Shade(Rgb),
    /// Back to how the theme was when its editor was opened, or came.
    UndoTheme,
    OriginalTheme,
    RenameTheme(String),
    Font(String),
    Change(Field),
    Toggle(Toggle),
    Power(Power),
    Plan(String),
    Window(H),
    /// Takes windows to a workspace.
    TakeTo(Vec<kit::win::H>, usize),
    CloseWindows(Vec<H>),
    Pin(String),
    /// Takes a piece off the bar, by place.
    Remove(usize),
    Insert(usize, Piece),
    Preset(usize),
    Tray(usize),
    /// Waits for new keys for a shortcut.
    Listen(Key),
    /// Opens or closes a list of Windows' shortcuts.
    Fold(usize),
    /// The app for a role; None goes back to the automatic choice.
    Choose(Role, Option<(String, String)>),
    /// The line icon of an app; None goes back to the automatic one.
    Symbol(String, Option<String>),
    /// Puts an app's icon in a section of the bar; None makes a new one.
    Section(String, Option<u8>),
    Back,
    /// Looks for a new version of the shell, or installs it.
    Update,
    Restart,
    Quit,
}

/// A shortcut that can be changed: one of ours, or one of Windows' by its
/// usual keys.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Own(Bind),
    Windows(&'static str),
}

/// How a shortcut is shown. The button next to it clears it or brings the
/// usual keys back.
#[derive(Clone, Debug, PartialEq)]
pub enum Caps {
    Set(String),
    Unset,
    /// Changed or off, with the keys or a word.
    Changed(String),
    /// Something else uses these keys now.
    Taken(String),
    Fixed(String),
    Listening,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Icon {
    Glyph(&'static str),
    App(Source),
    /// The cover of a song.
    Cover(Option<Cover>),
    /// Theme preview: background, the accents and text colour.
    Swatch([Rgb; 5]),
    /// One colour.
    Color(Rgb),
}

/// The control on the right side of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum More {
    None,
    Arrows(Field),
    /// How far along it is, from 0 to 1.
    Slider(Field, f32),
    Switch(bool),
    /// Keeps a background app's icon on the bar.
    Pin(String, bool),
    /// The current choice, with its list below when open.
    Drop(bool),
    /// One entry of that list, and whether it is the current one.
    Choice(bool),
    Keys(Caps),
    /// Leads to another page.
    Next,
    /// A pencil that opens the editor.
    Edit,
    /// Colours to choose from instead of a title.
    Dots(Vec<Rgb>),
    /// The name of the rows below it.
    Head,
    /// On the front page: an app with a large icon.
    Tile,
    /// On the front page: a way to another page.
    Card,
    /// On the front page: only an icon, at the bottom.
    Button,
    /// On the front page: a line of text at the bottom.
    Note,
    /// One of three lines about a song, next to its cover.
    Song(u8),
    /// Buttons: back, play or pause, on. Whether it plays, and whether the
    /// other two do something.
    Play(bool, bool, bool),
    /// Seven days of a calendar instead of a title.
    Week(Vec<(String, Day)>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Day {
    Name,
    Plain,
    Today,
    /// Belongs to the month before or after.
    Other,
}

/// A small button below the rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Foot {
    pub icon: &'static str,
    /// Only an icon when empty.
    pub title: String,
    pub act: Act,
}

/// What exactly is under the mouse in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Row,
    Less,
    More,
    Slide(f32),
    /// The button at the end of a row.
    Pin,
    Dot(usize),
    /// Clears or restores a shortcut.
    Undo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub icon: Icon,
    pub act: Act,
    pub more: More,
    /// Belongs to the opened row above.
    pub inside: bool,
}

impl Item {
    /// Turns the computer off, or leads there. Red while it's chosen.
    fn ends_all(&self) -> bool {
        matches!(self.act, Act::Power(Power::Restart | Power::Shutdown) | Act::Go(Page::Sure(Power::Restart | Power::Shutdown)))
    }
    /// Can't be chosen.
    pub fn passive(&self) -> bool {
        self.act == Act::None && !matches!(self.more, More::Arrows(_) | More::Slider(..))
    }
    pub fn new(icon: &'static str, title: &str, detail: &str, act: Act) -> Self {
        Self { title: title.into(), detail: detail.into(), icon: Icon::Glyph(icon), act, more: More::None, inside: false }
    }
    pub fn head(title: &str) -> Self {
        Self::new("", title, "", Act::None).with(More::Head)
    }
    pub fn with(self, more: More) -> Self {
        Self { more, ..self }
    }
}

pub struct Menu {
    pub hwnd: H,
    pub monitor: Monitor,
    pub rect: Rect,
    canvas: Canvas,
    pub page: Page,
    back: Vec<(Page, String, usize)>,
    /// Pages left by going back, to go forward to again.
    ahead: Vec<(Page, String, usize)>,
    hot_back: bool,
    /// The back button was pressed: letting go does nothing more.
    pub pressed: bool,
    pub text: String,
    pub items: Vec<Item>,
    pub foot: Vec<Foot>,
    /// The chosen row; the buttons below count on after the last one.
    pub sel: usize,
    /// Where the mouse was when the menu opened. It only counts once it moves.
    mouse: (i32, i32),
    scroll: usize,
    /// Opened from a bar icon: hangs next to it instead of in the middle.
    anchor: Option<(Rect, Side)>,
    /// The row whose slider is being dragged.
    pub sliding: Option<usize>,
    /// Where on the scroll bar's handle the mouse holds it.
    pub scrolling: Option<i32>,
    on_bar: bool,
    /// Stays open until it's closed, and can be moved.
    pub keep: bool,
    place: Option<(i32, i32)>,
    /// Where on the window the mouse holds it.
    pub moving: Option<(i32, i32)>,
    /// Size of the main menu and of the settings, if the user changed it.
    pub sizes: [Option<(i32, usize)>; 2],
    /// The edges being dragged.
    pub sizing: Option<u8>,
    on_grip: bool,
    /// Up and down go through the tabs instead of the rows.
    pub on_tabs: bool,
    /// The button of the player under the mouse.
    hot_play: Option<Spot>,
    hot_tab: Option<usize>,
    /// The colour being changed: hue, saturation, brightness.
    pub hsv: [f32; 3],
    /// The chosen one in a row of colours.
    pub dot: usize,
}

/// Edges of a window, added up for corners.
pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const TOP: u8 = 4;
pub const BOTTOM: u8 = 8;

/// Sizes of everything in the menu, in pixels.
#[derive(Clone, Copy)]
struct Geo {
    w: i32,
    h: i32,
    row: i32,
    pad: i32,
    head: i32,
    /// Width of the tabs, 0 without them.
    side: i32,
    rows: usize,
}

impl Geo {
    /// The nth visible row.
    fn line(&self, n: usize) -> Rect {
        let l = self.pad + self.side;
        Rect::new(l, self.pad + self.head + n as i32 * self.row, self.w - self.pad - l, self.row)
    }
}

const ROWS: usize = 10;
/// The main menu is a bit taller, for its front page.
const MAIN_ROWS: usize = 11;

impl Menu {
    pub fn new(hwnd: H, monitor: Monitor, page: Page, anchor: Option<(Rect, Side)>) -> Self {
        Self { hwnd, monitor, rect: Rect::default(), canvas: Canvas::new(1, 1), page, back: vec![], ahead: vec![], hot_back: false, pressed: false, text: String::new(), items: vec![], foot: vec![], sel: 0, mouse: (cursor().x, cursor().y), scroll: 0, anchor, sliding: None, scrolling: None, on_bar: false, keep: false, place: None, moving: None, sizes: [None; 2], sizing: None, on_grip: false, on_tabs: false, hot_play: None, hot_tab: None, hsv: [0.0; 3], dot: 0 }
    }

    /// Whether the settings are shown, with their tabs.
    pub fn tabbed(&self) -> bool {
        !self.keep && self.page.tab().is_some() && (!matches!(self.page, Page::Piece(_)) || self.back.iter().any(|b| b.0.tab().is_some()))
    }

    /// Which of the two sizes counts. Small menus next to the bar have none.
    fn kind(&self) -> Option<usize> {
        let first = self.back.first().map_or(&self.page, |b| &b.0);
        if self.tabbed() { Some(1) } else { matches!(first, Page::Root | Page::Apps).then_some(0) }
    }

    pub fn switch(&mut self, p: Page) {
        while self.back.last().is_some_and(|b| b.0.tab().is_some()) {
            self.back.pop();
        }
        self.ahead.clear();
        self.page = p;
        self.text.clear();
        (self.sel, self.scroll) = (0, 0);
    }

    /// Pages with places of their own instead of rows: the symbols, and the
    /// front page until typing turns it into a list.
    pub fn home(&self) -> bool {
        self.symbols() || (self.page == Page::Root && self.text.is_empty())
    }
    fn symbols(&self) -> bool {
        matches!(self.page, Page::Symbols(_))
    }
    /// How many symbols go next to each other.
    fn across(&self, w: i32, row: i32) -> i32 {
        (w / (row * 21 / 20)).max(1)
    }

    /// Where everything on the front page goes. Tiles that don't fit get none.
    fn places(&self, g: &Geo) -> Vec<Option<Rect>> {
        let s = self.monitor.scale;
        let gap = (6.0 * s) as i32;
        let (l, w) = (g.pad, g.w - g.pad * 2);
        let (top, bottom) = (g.pad + g.head, g.pad + g.head + g.rows as i32 * g.row);
        if self.symbols() {
            let n = self.across(w, g.row);
            return (0..)
                .zip(&self.items)
                .map(|(k, i)| {
                    let (x, y) = (k % n, k / n);
                    let r = Rect { l: l + w * x / n, t: top + y * g.row, r: l + w * (x + 1) / n, b: top + (y + 1) * g.row };
                    if i.more == More::Note { Some(Rect::new(l, bottom - g.row, w, g.row)) } else { (r.b <= bottom - g.row).then_some(r) }
                })
                .collect();
        }
        let count = |m: &More| self.items.iter().filter(|i| i.more == *m).count() as i32;
        let (tiles, cards, buttons) = (count(&More::Tile), count(&More::Card), count(&More::Button));
        let foot = bottom - g.row;
        let across = if w / 3 < (165.0 * s) as i32 { 2 } else { 3 };
        let (tall, lines) = (g.row * 6 / 5, (cards + across - 1) / across);
        let cards_at = foot - gap * 2 - lines * (tall + gap) + gap;
        let room = cards_at - gap * 2 - top;
        let least = g.row * 5 / 2;
        let cols = (w / (92.0 * s) as i32).max(1).min(tiles.max(1));
        let rows = (room / least).clamp(0, (tiles + cols - 1) / cols);
        let high = if rows > 0 { (room / rows).min(least * 3 / 2) } else { 0 };
        // What is left over goes above and below the tiles.
        let first = top + (room - high * rows) / 2;
        let cell = |n: i32, of: i32, gap: i32| (l + (w + gap) * n / of, l + (w + gap) * (n + 1) / of - gap);
        let (mut t, mut c, mut b) = (0, 0, 0);
        self.items
            .iter()
            .map(|i| match i.more {
                More::Tile => {
                    let (n, (x, r)) = (t, cell(t % cols, cols, 0));
                    t += 1;
                    (n < cols * rows).then(|| Rect { l: x, t: first + n / cols * high, r, b: first + (n / cols + 1) * high })
                }
                More::Card => {
                    let (y, (x, r)) = (cards_at + c / across * (tall + gap), cell(c % across, across, gap));
                    c += 1;
                    Some(Rect { l: x, t: y, r, b: y + tall })
                }
                More::Button => {
                    b += 1;
                    Some(Rect::new(l + w - (buttons - b + 1) * g.row, foot, g.row, g.row))
                }
                _ => Some(Rect::new(l, foot, w - buttons * g.row, g.row)),
            })
            .collect()
    }

    /// Arrow keys on the front page: to the nearest thing in that direction.
    pub fn walk(&mut self, dx: i32, dy: i32, t: &Theme) {
        let p = self.places(&self.geo(t));
        let Some(Some(from)) = p.get(self.sel).copied() else { return };
        let mid = |r: Rect| (r.l + r.r, r.t + r.b);
        let (x, y) = mid(from);
        let near = p.iter().enumerate().filter(|(i, _)| !self.items[*i].passive()).filter_map(|(i, r)| {
            let r = (*r)?;
            let (a, b) = mid(r);
            let (ahead, aside) = if dx != 0 { ((a - x) * dx, (b - y).abs()) } else { ((b - y) * dy, (a - x).abs()) };
            // Sideways it stays in its line.
            let ok = if dx != 0 { ahead > 0 && r.t < from.b && r.b > from.t } else { (if dy > 0 { r.t >= from.b } else { r.b <= from.t }) && ahead > 0 };
            ok.then_some((if dx != 0 { ahead } else { ahead * 8 + aside }, i))
        });
        if let Some((_, i)) = near.min() {
            self.sel = i;
        }
    }

    pub fn next_tab(&mut self, by: isize) {
        let at = self.page.tab().unwrap_or(0) as isize;
        self.switch(TABS[(at + by).rem_euclid(TABS.len() as isize) as usize].0.clone());
    }

    pub fn go(&mut self, p: Page) {
        if self.tabbed() && p.tab().is_some() && !p.below() {
            return self.switch(p);
        }
        self.on_tabs = false;
        self.ahead.clear();
        let old = std::mem::replace(&mut self.page, p);
        self.back.push((old, std::mem::take(&mut self.text), self.sel));
        self.sel = 0;
    }

    pub fn mouse_moved(&mut self) -> bool {
        let p = cursor();
        std::mem::replace(&mut self.mouse, (p.x, p.y)) != (p.x, p.y)
    }

    /// False when there is nowhere left to go back to.
    pub fn go_back(&mut self) -> bool {
        if !self.text.is_empty() {
            self.text.clear();
            self.sel = 0;
            return true;
        }
        self.leave()
    }

    /// Straight to the page before, whatever is typed here.
    pub fn leave(&mut self) -> bool {
        let Some(to) = self.back.pop() else {
            self.sel = if self.text.is_empty() { self.sel } else { 0 };
            return !std::mem::take(&mut self.text).is_empty();
        };
        let here = self.show(to);
        self.ahead.push(here);
        true
    }

    pub fn forward(&mut self) -> bool {
        let Some(to) = self.ahead.pop() else { return false };
        let here = self.show(to);
        self.back.push(here);
        true
    }

    /// After a change that moved what the pages ahead are about.
    pub fn forget_ahead(&mut self) {
        self.ahead.clear();
    }

    fn show(&mut self, to: (Page, String, usize)) -> (Page, String, usize) {
        let here = (std::mem::replace(&mut self.page, to.0), std::mem::replace(&mut self.text, to.1), std::mem::replace(&mut self.sel, to.2));
        self.on_tabs &= self.tabbed();
        here
    }

    pub fn step(&mut self, by: isize) {
        let n = (self.items.len() + self.foot.len()) as isize;
        let mut at = self.sel as isize;
        for _ in 0..n {
            // Single steps wrap around, bigger ones stop at the ends.
            at = if by.abs() == 1 { (at + by).rem_euclid(n) } else { (at + by).clamp(0, n - 1) };
            if by.abs() != 1 || !self.items.get(at as usize).is_some_and(|i| i.passive()) {
                self.sel = at as usize;
                return;
            }
        }
    }

    /// What Enter does on row or button `i`.
    pub fn act_at(&self, i: usize) -> Option<Act> {
        self.items.get(i).map(|x| &x.act).or_else(|| self.foot.get(i.checked_sub(self.items.len())?).map(|f| &f.act)).cloned()
    }

    /// Whether there is a line to type in.
    pub fn typed(&self) -> bool {
        !self.keep && !matches!(self.page, Page::Slot(_) | Page::Volume | Page::Music | Page::Ambience | Page::Network | Page::Calendar(_))
    }

    fn geo(&self, t: &Theme) -> Geo {
        let s = self.monitor.scale;
        let row = ((t.font_size * 2.7) * s) as i32;
        let pad = ((8.0 + t.radius * 0.3) * s) as i32;
        let head = if !self.typed() && !self.keep { 0 } else { (row as f32 * 1.25) as i32 };
        let kind = self.kind();
        let own = kind.and_then(|k| self.sizes[k]);
        let w = match (&self.page, self.anchor) {
            _ if own.is_some() => own.unwrap_or_default().0 as f32,
            _ if kind == Some(1) => 860.0,
            _ if kind == Some(0) => 620.0,
            (Page::Calendar(_), _) => 320.0,
            (Page::Mixer, _) => 440.0,
            (_, Some(_)) => 400.0,
            _ => 600.0,
        };
        let a = self.monitor.area;
        let gap = (t.gap * s) as i32;
        let beside = self.anchor.filter(|a| a.1.upright()).map_or(0, |a| a.0.w());
        let w = ((w * s) as i32).min(a.w() - beside - if kind.is_some() { gap * 2 } else { 0 });
        // A menu in the middle keeps its height, so it doesn't jump while
        // typing. So does one with a size of its own.
        let n = self.items.len();
        let rows = match (own, kind) {
            // As many lines as all symbols take, also while searching.
            _ if self.symbols() => (kit::symbols::ALL.len() as i32 + 2 + self.across(w - pad * 2, row) - 1) as usize / self.across(w - pad * 2, row) as usize + 1,
            (Some((_, rows)), _) => rows,
            (_, Some(1)) => 14,
            (_, Some(0)) => MAIN_ROWS,
            _ if self.anchor.is_some() || self.keep => n.clamp(1, ROWS),
            _ => ROWS,
        };
        let room = match self.anchor {
            Some((s, Side::Top)) => a.b - s.b,
            Some((s, Side::Bottom)) => s.t - a.t,
            _ => a.h(),
        } - gap * 2;
        let rest = head + if self.foot.is_empty() { 0 } else { row } + pad * 2;
        let rows = rows.min(((room - rest) / row).max(1) as usize);
        let side = if self.tabbed() { (t.font_size * 13.5 * s) as i32 } else { 0 };
        Geo { w, h: rest + rows as i32 * row, row, pad, head, side, rows }
    }

    /// Where the window goes with this size.
    fn spot(&self, w: i32, h: i32, t: &Theme) -> Rect {
        let a = self.monitor.area;
        match self.anchor {
            Some((s, side)) => beside(s, side, a, w, h, (t.gap * self.monitor.scale) as i32),
            None if self.place.is_some() => self.place.map(|(x, y)| Rect::new(x, y, w, h)).unwrap_or_default(),
            None => Rect::new(a.l + (a.w() - w) / 2, a.t + (a.h() - h) / 3, w, h),
        }
    }

    /// The edges under the mouse that can be dragged to change the size.
    pub fn edges(&self, x: i32, y: i32) -> u8 {
        if self.kind().is_none() {
            return 0;
        }
        let s = self.monitor.scale;
        let (thin, corner) = ((4.0 * s) as i32, (16.0 * s) as i32);
        let (w, h) = (self.rect.w(), self.rect.h());
        let free = match self.anchor {
            Some((_, Side::Top)) => LEFT | RIGHT | BOTTOM,
            Some((_, Side::Bottom)) => LEFT | RIGHT | TOP,
            Some((_, Side::Left)) => RIGHT | TOP | BOTTOM,
            Some((_, Side::Right)) => LEFT | TOP | BOTTOM,
            None => LEFT | RIGHT | TOP | BOTTOM,
        };
        let near = |d: i32| [d < thin, d < corner];
        let (l, r, u, b) = (near(x), near(w - 1 - x), near(y), near(h - 1 - y));
        let mut e = 0;
        for (bit, side, across) in [(LEFT, l, u[1] || b[1]), (RIGHT, r, u[1] || b[1]), (TOP, u, l[1] || r[1]), (BOTTOM, b, l[1] || r[1])] {
            // Close to a corner both of its edges are easier to hit.
            if free & bit != 0 && (side[0] || (side[1] && across && (l[0] || r[0] || u[0] || b[0]))) {
                e |= bit;
            }
        }
        // The corner with the grip is as large as it looks.
        let grip = RIGHT | BOTTOM;
        if x + y > w + h - corner && x < w && y < h && free & grip == grip { grip } else { e }
    }

    /// Follows the mouse with the edges it holds. The window stays in its
    /// place next to the bar or in the middle, so the other side moves too.
    pub fn resize(&mut self, m: Point, t: &Theme) -> bool {
        let (Some(e), Some(kind)) = (self.sizing, self.kind()) else { return false };
        let (g, a, s) = (self.geo(t), self.monitor.area, self.monitor.scale);
        let gap = (t.gap * s) as i32;
        let (mid, l, r) = match self.anchor {
            Some((b, _)) => (b.l + b.w() / 2, a.l + gap, a.r - gap),
            None => (a.l + a.w() / 2, a.l, a.r),
        };
        let w = match e {
            _ if e & (LEFT | RIGHT) == 0 => g.w,
            _ if let Some((b, Side::Left)) = self.anchor => m.x - b.r - gap,
            _ if let Some((b, Side::Right)) = self.anchor => b.l - gap - m.x,
            _ if e & LEFT != 0 => if mid * 2 - m.x > r { r - m.x } else { (mid - m.x) * 2 },
            _ => if mid * 2 - m.x < l { m.x - l } else { (m.x - mid) * 2 },
        };
        let h = match (e & (TOP | BOTTOM), self.anchor) {
            (0, _) => g.h,
            (_, Some((b, Side::Top))) => m.y - b.b - gap,
            (_, Some((b, Side::Bottom))) => b.t - gap - m.y,
            // Next to an upright bar the top and bottom move together.
            (edge, Some((b, _))) => {
                let (mid, t, b) = (b.t + b.h() / 2, a.t + gap, a.b - gap);
                match edge {
                    TOP => if mid * 2 - m.y > b { b - m.y } else { (mid - m.y) * 2 },
                    _ => if mid * 2 - m.y < t { m.y - t } else { (m.y - mid) * 2 },
                }
            }
            (BOTTOM, None) => (m.y - a.t - a.h() / 3) * 3 / 2,
            (_, None) => a.h() - (m.y - a.t) * 3,
        };
        let (least, few) = if kind == 1 { (600, TABS.len() as i32) } else { (360, 9) };
        let most = ((a.w() - gap * 2) as f32 / s) as i32;
        let rows = ((h - (g.h - g.rows as i32 * g.row) + g.row / 2) / g.row).max(few);
        let new = Some((((w as f32 / s) as i32).clamp(least.min(most), most), rows as usize));
        std::mem::replace(&mut self.sizes[kind], new) != new
    }

    /// The end of a drag: what it was made to be, not what was asked for.
    pub fn sized(&mut self, t: &Theme) {
        self.sizing = None;
        if let Some(k) = self.kind()
            && let Some((w, _)) = self.sizes[k]
        {
            self.sizes[k] = Some((w, self.geo(t).rows));
        }
    }

    fn tab_rect(&self, i: usize, g: &Geo) -> Rect {
        Rect::new(g.pad, g.pad + g.head + i as i32 * g.row, g.side - (10.0 * self.monitor.scale) as i32, g.row)
    }

    pub fn tab_at(&self, x: i32, y: i32, t: &Theme) -> Option<usize> {
        let g = self.geo(t);
        (0..TABS.len()).find(|i| g.side > 0 && self.tab_rect(*i, &g).has(x, y))
    }

    /// Lights up what isn't a row: tabs, the corner and the way back. True if that changed.
    pub fn hover(&mut self, x: i32, y: i32, t: &Theme) -> bool {
        let edge = self.edges(x, y) != 0;
        let play = self.at(x, y, t).filter(|a| matches!(self.items.get(a.0).map(|i| &i.more), Some(More::Play(..)))).map(|a| a.1);
        let dot = self.at(x, y, t).and_then(|a| if let Spot::Dot(n) = a.1 { Some(n) } else { None }).unwrap_or(self.dot);
        let new = (self.tab_at(x, y, t), edge, !edge && self.on_back(x, y, t), play, dot);
        let old = (self.hot_tab, self.on_grip, self.hot_back, self.hot_play, self.dot);
        (self.hot_tab, self.on_grip, self.hot_back, self.hot_play, self.dot) = new;
        old != new
    }

    /// Works out the size, moves the window and draws everything.
    pub fn draw(&mut self, t: &Theme, icons: &mut Icons) {
        // Tiles that don't fit are left out, so the keyboard can't reach them.
        let mut places = if self.home() { self.places(&self.geo(t)) } else { vec![] };
        if self.home() {
            let mut fits = places.iter().map(|p| p.is_some());
            self.items.retain(|_| fits.next().unwrap_or(true));
            places.retain(|p| p.is_some());
        }
        self.sel = self.sel.min((self.items.len() + self.foot.len()).saturating_sub(1));
        // Never on a heading.
        if self.items.get(self.sel).is_some_and(|i| i.passive()) {
            let n = self.items.iter().skip(self.sel).position(|i| !i.passive()).map(|n| n + self.sel);
            self.sel = n.or_else(|| self.items.iter().position(|i| !i.passive())).unwrap_or(self.sel);
        }
        let g = self.geo(t);
        let Geo { w, h, row, pad, head, rows, .. } = g;
        let r = self.spot(w, h, t);
        let tabbed = g.side > 0;
        let tabs: Vec<Rect> = if tabbed { (0..TABS.len()).map(|i| self.tab_rect(i, &g)).collect() } else { vec![] };
        let s = self.monitor.scale;
        let radius = t.radius * s;
        let moved = r != self.rect;
        if moved {
            self.rect = r;
            self.canvas = Canvas::new(w, h);
        }
        if self.sel < self.items.len() {
            self.scroll = self.scroll.min(self.sel).max((self.sel + 1).saturating_sub(rows));
        }
        self.scroll = if self.home() { 0 } else { self.scroll.min(self.items.len().saturating_sub(rows)) };
        let (home, date) = (self.home(), self.items.get(self.sel).filter(|i| i.more == More::Button || (i.more == More::Tile && i.title.chars().count() > 12)).map(|i| (i.more == More::Button, i.title.clone())));
        let root = self.page == Page::Root;
        let thumb = self.thumb(t);
        let kind = self.kind();
        let c = &mut self.canvas;
        c.clear();
        panel(c, t, s, t.accent);
        let (font, glyph) = (t.font_size * s, (t.font_size + 3.0) * s);
        if self.keep {
            let r = Rect::new(pad, pad, w - pad * 2, head - pad / 2);
            c.text(Rect { r: r.l + row, ..r }, Align::Center, GLYPHS, glyph, t.accent, "\u{E9E9}");
            c.text(Rect { l: r.l + row + pad / 2, r: r.r - row, ..r }, Align::Left, &t.font, font * 1.15, t.fg, self.page.title());
            c.text(Rect { l: r.r - row, ..r }, Align::Center, GLYPHS, font, t.quiet(), "\u{E8BB}");
            c.fill(Rect::new(pad, pad + head - pad / 2, w - pad * 2, 1), 0.0, t.line(), 1.0);
        } else if head > 0 {
            let big = font * 1.15;
            let r = Rect::new(pad, pad, w - pad * 2, head - pad);
            let (color, a) = t.field();
            c.fill(r, (t.radius * 0.6).min(12.0) * s, color, a);
            if self.hot_back && !self.back.is_empty() {
                let (color, a) = t.picked();
                c.fill(Rect::new(r.l, r.t + (r.h() - row) / 2, row, row).shrink(s as i32), (t.radius * 0.5).min(10.0) * s, color, a);
            }
            c.text(Rect::new(r.l, r.t, row, r.h()), Align::Center, GLYPHS, glyph, t.accent, if self.back.is_empty() { "\u{E721}" } else { "\u{E72B}" });
            let x = r.l + row + pad / 2;
            let room = Rect { l: x, t: r.t, r: r.r - pad, b: r.b };
            if self.text.is_empty() {
                c.text(Rect { l: x + (8.0 * s) as i32, ..room }, Align::Left, &t.font, big, t.quiet(), if tabbed && !self.page.below() { "Search the settings" } else { self.page.title() });
            } else {
                c.text(room, Align::Left, &t.font, big, t.fg, &self.text);
            }
            // Measured with a full stop because trailing spaces count as nothing.
            let tw = if self.text.is_empty() { 0 } else { c.measure(&t.font, big, &format!("{}.", self.text)) - c.measure(&t.font, big, ".") };
            c.fill(Rect::new((x + tw + (3.0 * s) as i32).min(r.r), r.t + r.h() / 4, (2.0 * s) as i32, r.h() / 2), 0.0, t.cursor, 1.0);
        }
        if self.items.is_empty() {
            c.text(g.line(0), Align::Center, &t.font, font, t.quiet(), "Nothing found");
        }
        for (i, (r, tab)) in tabs.iter().zip(&TABS).enumerate() {
            let now = self.page.tab() == Some(i) && self.text.is_empty();
            let round = (t.radius * 0.5).min(10.0) * s;
            if now || self.hot_tab == Some(i) {
                let (color, a) = if now { t.picked() } else { t.hover() };
                c.fill(r.shrink(s as i32), round, color, a);
            }
            if now && self.on_tabs {
                c.stroke(r.shrink(s as i32), round, s, t.accent);
            }
            c.text(Rect { r: r.l + row, ..*r }, Align::Center, GLYPHS, glyph, t.accent, tab.1);
            c.text(Rect { l: r.l + row + pad / 2, ..*r }, Align::Left, &t.font, font, if now { t.fg } else { t.fg.mix(t.bg, 0.15) }, tab.2);
        }
        if tabbed {
            c.fill(Rect::new(pad + g.side - (5.0 * s) as i32, pad + head + pad / 2, (s as i32).max(1), h - head - pad * 3), 0.0, t.line(), 1.0);
        }
        for (i, (item, r)) in self.items.iter().zip(&places).enumerate() {
            let (r, on) = (r.unwrap_or_default(), i == self.sel);
            let round = (t.radius * 0.6).min(12.0) * s;
            let (lit, a) = t.picked();
            match item.more {
                More::Tile => {
                    if on {
                        c.fill(r.shrink((2.0 * s) as i32), round, lit, a);
                    }
                    let (size, line) = ((row as f32 * 1.15) as i32, (font * 1.5) as i32);
                    let gap = (7.0 * s) as i32;
                    let y = r.t + (r.h() - size - gap - line) / 2;
                    let spot = Rect::new((r.l + r.r - size) / 2, y, size, size);
                    if let Icon::App(src) = &item.icon {
                        match icons.get(src, size, t) {
                            Some(p) => c.image(spot.l, spot.t, p, 1.0),
                            None => c.text(spot, Align::Center, GLYPHS, size as f32 * 0.7, t.quiet(), "\u{ECAA}"),
                        }
                    }
                    let name = Rect { l: r.l + gap / 2, t: y + size + gap, r: r.r - gap / 2, b: y + size + gap + line };
                    c.text(name, Align::Center, &t.font, font * 0.88, if on { t.fg } else { t.fg.mix(t.bg, 0.2) }, &item.title);
                }
                More::Card => {
                    let (color, rest) = t.field();
                    let (color, a) = if on { (lit, a) } else { (color, rest) };
                    c.fill(r, round, color, a);
                    let icon = Rect { l: r.l + pad / 2, r: r.l + pad / 2 + row, ..r };
                    match &item.icon {
                        Icon::Swatch(colors) => {
                            let d = (font * 0.95) as i32;
                            for (k, col) in colors.iter().enumerate() {
                                let dot = Rect::new((icon.l + icon.r - d * 3) / 2 + d * k as i32 / 2, (r.t + r.b - d) / 2, d, d);
                                c.fill(dot, d as f32 / 2.0, *col, 1.0);
                                c.stroke(dot, d as f32 / 2.0, s.max(1.0), t.fg.mix(t.bg, 0.55));
                            }
                        }
                        Icon::Glyph(g) => c.text(icon, Align::Center, GLYPHS, glyph, t.accent, g),
                        Icon::App(_) | Icon::Cover(_) | Icon::Color(_) => {}
                    }
                    c.text(Rect { l: icon.r + pad / 2, r: r.r - pad / 2, ..r }, Align::Left, &t.font, font, t.fg, &item.title);
                }
                More::Button => {
                    if on {
                        c.fill(r.shrink((2.0 * s) as i32), round, lit, a);
                    }
                    // The symbol an app has now.
                    if item.detail == "now" {
                        c.stroke(r.shrink((2.0 * s) as i32), round, s.max(1.0), t.accent3);
                    }
                    if let Icon::Glyph(g) = item.icon {
                        c.text(r, Align::Center, GLYPHS, if root { glyph } else { glyph * 1.25 }, if on { t.fg } else { t.accent }, g);
                    }
                }
                // The name of the button next to it, a long app name in full,
                // or the date.
                _ => match &date {
                    Some((true, name)) => c.text(r, if root { Align::Right } else { Align::Center }, &t.font, font * 0.95, t.fg, name),
                    Some((_, name)) => c.text(Rect { l: r.l + pad / 2, ..r }, Align::Left, &t.font, font * 0.95, t.fg, name),
                    None if !root => {}
                    None => c.text(Rect { l: r.l + pad / 2, ..r }, Align::Left, &t.font, font * 0.95, t.quiet(), &item.title),
                },
            }
        }
        for (i, item) in self.items.iter().enumerate().skip(self.scroll).take(if home { 0 } else { rows }) {

            let r = g.line(i - self.scroll);
            if item.more == More::Head {
                let name = Rect { l: r.l + pad, t: r.t + row / 5, ..r };
                c.text(name, Align::Left, &t.font, font * 0.9, t.accent2, &item.title);
                let after = name.l + c.measure(&t.font, font * 0.9, &item.title) + pad;
                c.fill(Rect::new(after, (name.t + name.b) / 2, (r.r - pad - after).max(0), (s as i32).max(1)), 0.0, t.line(), 1.0);
                continue;
            }
            if let More::Week(days) = &item.more {
                for (k, (text, day)) in days.iter().enumerate() {
                    let cell = Rect { l: r.l + r.w() * k as i32 / 7, r: r.l + r.w() * (k as i32 + 1) / 7, ..r };
                    let color = match day {
                        Day::Today => {
                            let d = (row - (4.0 * s) as i32).min(cell.w());
                            let spot = Rect::new((cell.l + cell.r - d) / 2, (cell.t + cell.b - d) / 2, d, d);
                            c.fill(spot, (t.radius * s).min(d as f32 / 2.0), t.accent, 1.0);
                            t.bg
                        }
                        Day::Plain => t.fg,
                        Day::Name => t.accent2,
                        Day::Other => t.bg.mix(t.fg, 0.38),
                    };
                    c.text(cell, Align::Center, &t.font, if *day == Day::Name { font * 0.85 } else { font }, color, text);
                }
                continue;
            }
            if let More::Song(line) = item.more {
                let tall = row * 3 - pad;
                if let Icon::Cover(cover) = &item.icon {
                    let spot = Rect::new(r.l + pad / 2, r.t + pad / 2, tall, tall);
                    let round = (t.radius * 0.6).min(12.0) * s;
                    match cover {
                        Some(p) => c.image(spot.l, spot.t, &rounded(resize(&p.0, tall), round), 1.0),
                        None => {
                            let (color, a) = t.picked();
                            c.fill(spot, round, color, a);
                            c.text(spot, Align::Center, GLYPHS, tall as f32 * 0.4, t.accent, "\u{EC4F}");
                        }
                    }
                }
                let (size, color) = [(font * 1.1, t.fg), (font, t.fg.mix(t.bg, 0.2)), (font * 0.88, t.accent3)][line.min(2) as usize];
                // Closer together than rows, in the middle of the cover.
                let text = Rect { l: r.l + tall + pad * 2, t: r.t + (1 - line as i32) * row / 5, r: r.r - pad / 2, b: r.b + (1 - line as i32) * row / 5 };
                c.text(text, Align::Left, &t.font, size, color, &item.title);
                continue;
            }
            if let More::Play(playing, back, on) = item.more {
                let picked = i == self.sel;
                for (spot, glyph_of, works) in [(Spot::Less, "\u{F8AC}", back), (Spot::Row, if playing { "\u{F8AE}" } else { "\u{F5B0}" }, true), (Spot::More, "\u{F8AD}", on)] {
                    let b = player_button(r, spot, s);
                    let hot = self.hot_play == Some(spot) && works;
                    let round = b.h() as f32 / 2.0;
                    if spot == Spot::Row {
                        c.fill(b, round, if hot { t.accent.mix(t.fg, 0.3) } else { t.accent }, 1.0);
                        if picked && self.hot_play.is_none() {
                            c.stroke(b.shrink(-(2.0 * s) as i32), round, s, t.fg);
                        }
                    } else if hot {
                        let (color, a) = t.picked();
                        c.fill(b, round, color, a);
                    }
                    c.text(b, Align::Center, GLYPHS, glyph, if spot == Spot::Row { t.bg } else if works { t.fg } else { t.fg.mix(t.bg, 0.65) }, glyph_of);
                }
                continue;
            }
            if let More::Dots(colors) = &item.more {
                for (n, col) in colors.iter().enumerate() {
                    let cell = dot(r, n, s);
                    let d = row * 3 / 5;
                    let spot = Rect::new((cell.l + cell.r - d) / 2, (cell.t + cell.b - d) / 2, d, d);
                    if i == self.sel && !self.on_tabs && self.dot.min(colors.len() - 1) == n {
                        c.stroke(spot.shrink(-(3.0 * s) as i32), d as f32 / 2.0 + 3.0 * s, (1.5 * s).max(1.0), t.fg);
                    }
                    c.fill(spot, d as f32 / 2.0, *col, 1.0);
                    c.stroke(spot, d as f32 / 2.0, s.max(1.0), t.fg.mix(t.bg, 0.55));
                }
                continue;
            }
            // A list that belongs to the row above it sits in its own, inset box.
            let r = if item.inside || matches!(item.more, More::Choice(_)) {
                let r = Rect { l: r.l + row / 2, ..r };
                c.fill(r, 0.0, t.fg, 0.05);
                r
            } else {
                r
            };
            let on = i == self.sel && !item.passive() && !self.on_tabs;
            let red = on && item.ends_all();
            if on {
                let (color, a) = if red { (t.ansi[1], 0.16) } else { t.picked() };
                c.fill(r.shrink(s as i32), (t.radius * 0.5).min(10.0) * s, color, a);
            }
            let size = (row as f32 * 0.58) as i32;
            let at = (r.l + (row - size) / 2, r.t + (row - size) / 2);
            match &item.icon {
                Icon::Glyph(g) => c.text(Rect::new(r.l, r.t, row, row), Align::Center, GLYPHS, glyph, if red { t.ansi[1] } else { t.accent }, g),
                Icon::App(src) => match icons.get(src, size, t) {
                    Some(p) => c.image(at.0, at.1, p, 1.0),
                    None => c.text(Rect::new(r.l, r.t, row, row), Align::Center, GLYPHS, glyph, t.quiet(), "\u{ECAA}"),
                },
                Icon::Cover(_) => {}
                Icon::Color(col) => {
                    let spot = Rect::new(at.0, at.1, size, size);
                    let round = (t.radius * 0.5).min(7.0) * s;
                    c.fill(spot, round, *col, 1.0);
                    c.stroke(spot, round, s.max(1.0), t.fg.mix(t.bg, 0.55));
                }
                Icon::Swatch(colors) => {
                    let part = size / colors.len() as i32;
                    for (k, col) in colors.iter().enumerate() {
                        c.fill(Rect::new(at.0 + part * k as i32, at.1, part, size), 0.0, *col, 1.0);
                    }
                }
            }
            let quiet = if on { t.accent2 } else { t.quiet() };
            let k = control(r, s);
            let dw = match &item.more {
                More::Arrows(_) => {
                    let cell = r.h();
                    c.text(Rect { r: k.l + cell, ..k }, Align::Center, GLYPHS, font * 0.8, quiet, "\u{E76B}");
                    c.text(Rect { l: k.r - cell, ..k }, Align::Center, GLYPHS, font * 0.8, quiet, "\u{E76C}");
                    c.text(Rect { l: k.l + cell, r: k.r - cell, ..k }, Align::Center, &t.font, font, quiet, &item.detail);
                    k.w()
                }
                More::Slider(f @ (Field::Hue | Field::Saturation | Field::Brightness), at) => {
                    let track = track(*f, r, s);
                    let high = (10.0 * s) as i32;
                    let [h, sat, v] = self.hsv;
                    let along = |k: f32| Rgb::from_hsv(match f { Field::Hue => [k * 359.0, 1.0, 1.0], Field::Saturation => [h, k, v.max(0.35)], _ => [h, sat, k] });
                    let line: Vec<[u8; 4]> = (0..track.w()).map(|x| along(x as f32 / track.w() as f32)).map(|c| [c.0, c.1, c.2, 255]).collect();
                    let bar = Image { w: track.w(), h: high, px: (0..high).flat_map(|_| line.iter().copied()).collect() };
                    c.image(track.l, (r.t + r.b - high) / 2, &rounded(bar, high as f32 / 2.0), 1.0);
                    let (x, knob) = (track.l + (track.w() as f32 * at) as i32, (8.0 * s) as i32);
                    let spot = Rect::new(x - knob, (r.t + r.b) / 2 - knob, knob * 2, knob * 2);
                    c.fill(spot, knob as f32, along(*at), 1.0);
                    c.stroke(spot, knob as f32, (2.0 * s).max(1.0), if on { t.fg } else { t.fg.mix(t.bg, 0.25) });
                    c.text(Rect { l: track.r, ..k }, Align::Right, &t.font, font, quiet, &item.detail);
                    k.w()
                }
                More::Slider(f, at) => {
                    let track = track(*f, r, s);
                    let off = item.detail == "off";
                    let (mid, thick) = ((r.t + r.b) / 2, (4.0 * s) as i32);
                    let line = Rect::new(track.l, mid - thick / 2, track.w(), thick);
                    let x = track.l + (track.w() as f32 * at) as i32;
                    c.fill(line, thick as f32 / 2.0, t.line(), 1.0);
                    c.fill(Rect { r: x, ..line }, thick as f32 / 2.0, if off { t.quiet() } else { t.accent }, 1.0);
                    let knob = (6.0 * s) as i32;
                    c.fill(Rect::new(x - knob, mid - knob, knob * 2, knob * 2), knob as f32, if on { t.fg } else if off { t.quiet() } else { t.accent }, 1.0);
                    c.text(Rect { l: track.r, ..k }, Align::Right, &t.font, font, quiet, &item.detail);
                    if *f == Field::Seek { r.r - track.l } else { k.w() }
                }
                More::Switch(yes) => {
                    let (w, h) = ((34.0 * s) as i32, (18.0 * s) as i32);
                    let b = Rect::new(k.r - w - (4.0 * s) as i32, r.t + (r.h() - h) / 2, w, h);
                    c.fill(b, h as f32 / 2.0, if *yes { t.accent } else { t.line() }, 1.0);
                    let d = h - (6.0 * s) as i32;
                    let x = if *yes { b.r - d - (3.0 * s) as i32 } else { b.l + (3.0 * s) as i32 };
                    c.fill(Rect::new(x, b.t + (3.0 * s) as i32, d, d), d as f32 / 2.0, if *yes { t.bg } else { t.fg }, 1.0);
                    w + pad
                }
                More::Pin(_, yes) => {
                    c.text(Rect { l: k.r - r.h(), ..k }, Align::Center, GLYPHS, font, if *yes { t.accent } else { t.quiet() }, if *yes { "\u{E840}" } else { "\u{E718}" });
                    r.h()
                }
                More::Drop(open) => {
                    c.stroke(r.shrink((2.0 * s) as i32), (t.radius * 0.5).min(8.0) * s, s, if on || *open { t.accent } else { t.line() });
                    c.text(Rect { l: k.r - r.h(), ..k }, Align::Center, GLYPHS, font * 0.8, quiet, if *open { "\u{E70E}" } else { "\u{E70D}" });
                    let dw = if item.detail.is_empty() { 0 } else { c.measure(&t.font, font, &item.detail) + pad };
                    c.text(Rect { l: k.r - r.h() - dw, r: k.r - r.h(), ..k }, Align::Right, &t.font, font, quiet, &item.detail);
                    r.h() + dw
                }
                More::Edit => {
                        c.text(Rect { l: k.r - r.h(), ..k }, Align::Center, GLYPHS, font, if on { t.accent3 } else { t.fg.mix(t.bg, 0.6) }, "\u{E70F}");
                    let dw = if item.detail.is_empty() { 0 } else { c.measure(&t.font, font, &item.detail) + pad };
                    c.text(Rect { l: k.r - r.h() - dw, r: k.r - r.h(), ..k }, Align::Right, &t.font, font, quiet, &item.detail);
                    r.h() + dw
                }
                More::Next => {
                    let dw = if item.detail.is_empty() { 0 } else { (c.measure(&t.font, font, &item.detail) + pad).min(r.w() * 3 / 5) };
                    c.text(Rect { l: k.r - r.h(), ..k }, Align::Center, GLYPHS, font * 0.8, quiet, "\u{E76C}");
                    c.text(Rect { l: k.r - r.h() - dw, r: k.r - r.h(), ..k }, Align::Right, &t.font, font, quiet, &item.detail);
                    r.h() + dw
                }
                More::Keys(caps) => {
                    let button = match caps {
                        Caps::Set(_) => "\u{E711}",
                        Caps::Changed(_) => "\u{E7A7}",
                        _ => "",
                    };
                    if on && !button.is_empty() {
                        c.text(Rect { l: k.r - r.h(), ..k }, Align::Center, GLYPHS, font * 0.8, quiet, button);
                    }
                    let end = k.r - r.h();
                    let word = |c: &Canvas, s: &str, color| {
                        let dw = c.measure(&t.font, font, s) + pad;
                        c.text(Rect { l: end - dw, r: end, ..k }, Align::Right, &t.font, font, color, s);
                        r.h() + dw
                    };
                    match caps {
                        Caps::Unset => word(c, if on { "click to set" } else { "none" }, t.quiet()),
                        Caps::Taken(s) => word(c, s, t.quiet()),
                        Caps::Changed(s) if s == "off" => word(c, s, t.quiet()),
                        Caps::Listening => {
                            let text = "press the new keys";
                            let dw = c.measure(&t.font, font, text) + pad * 2;
                            let b = Rect { l: k.r - dw, t: r.t + row / 7, r: k.r, b: r.b - row / 7 };
                            c.stroke(b, (t.radius * 0.4).min(6.0) * s, (1.5 * s).max(1.0), t.accent);
                            c.text(b, Align::Center, &t.font, font, t.accent, text);
                            dw + pad
                        }
                        Caps::Set(keys) | Caps::Changed(keys) | Caps::Fixed(keys) => {
                            // One key cap per key, from the right.
                            let (mut x, small) = (end, font * 0.88);
                            for part in keys.split('+').rev() {
                                let cw = (c.measure(&t.font, small, part) + pad).max(row * 5 / 8);
                                let cap = Rect { l: x - cw, t: r.t + row / 6, r: x, b: r.b - row / 6 };
                                let round = (t.radius * 0.35).min(5.0) * s;
                                c.fill(cap, round, t.fg, 0.09);
                                c.stroke(cap, round, s.max(1.0), t.line());
                                c.text(cap, Align::Center, &t.font, small, match caps {
                                    Caps::Fixed(_) => t.quiet(),
                                    Caps::Changed(_) => t.accent3,
                                    _ => t.fg,
                                }, part);
                                x = cap.l - (4.0 * s) as i32;
                            }
                            r.r - x
                        }
                    }
                }
                More::Choice(_) | More::Week(_) | More::Head | More::Tile | More::Card | More::Button | More::Note | More::Song(_) | More::Play(..) | More::Dots(_) => 0,
                More::None if item.detail.is_empty() => 0,
                More::None => {
                    let dw = (c.measure(&t.font, font, &item.detail) + pad).min(r.w() / 2);
                    c.text(Rect { l: r.r - dw - pad / 2, t: r.t, r: r.r - pad / 2, b: r.b }, Align::Right, &t.font, font, quiet, &item.detail);
                    dw
                }
            };
            let x = if matches!(item.more, More::Slider(Field::Seek, _)) { r.l + pad / 2 } else { r.l + row + pad / 2 };
            c.text(Rect { l: x, t: r.t, r: r.r - dw - pad / 2, b: r.b }, Align::Left, &t.font, font, if red { t.ansi[1] } else if item.more == More::Choice(true) { t.accent2 } else { t.fg }, &item.title);
        }
        if let Some(bar) = thumb {
            let hot = self.on_bar || self.scrolling.is_some();
            // Thin until the mouse is on it.
            let r = Rect { l: bar.r - ((if hot { 7.0 } else { 4.0 }) * s) as i32, ..bar };
            c.fill(r, r.w() as f32 / 2.0, if hot { t.accent } else { t.fg }, if hot { 0.9 } else { 0.4 });
        }
        for (i, f) in self.foot.iter().enumerate() {
            let r = foot(i, &self.foot, w, h, row, pad);
            let on = self.sel == self.items.len() + i;
            if i == 0 {
                c.fill(Rect::new(pad, r.t, w - pad * 2, 1), 0.0, t.line(), 1.0);
            }
            if on {
                let (color, a) = t.picked();
                c.fill(r.shrink((3.0 * s) as i32), (t.radius * 0.5).min(8.0) * s, color, a);
            }
            c.text(Rect { r: r.l + row, ..r }, Align::Center, GLYPHS, glyph, if on { t.fg } else { t.accent }, f.icon);
            c.text(Rect { l: r.l + row + pad / 2, ..r }, Align::Left, &t.font, font, t.fg, &f.title);
        }
        if let Some(kind) = kind {
            // Three small dots in the corner that can be dragged.
            let (left, up) = (matches!(self.anchor, Some((_, Side::Right))), matches!(self.anchor, Some((_, Side::Bottom))));
            let dot = ((if kind == 1 { 2.5 } else { 2.0 }) * s).max(2.0) as i32;
            let step = dot * 2;
            let inner = (t.radius * 0.3 * s) as i32 + dot * 2;
            for (x, y) in [(0, 0), (1, 0), (0, 1)] {
                let y = h - inner - y * step;
                let x = w - inner - x * step;
                let at = Rect::new(if left { w - x - dot } else { x }, if up { h - y - dot } else { y }, dot, dot);
                c.fill(at, dot as f32 / 2.0, if self.on_grip || self.sizing.is_some() { t.accent } else { t.quiet() }, 0.9);
            }
        }
        if moved {
            // Right before the new picture, so the old one is never seen in it.
            glass(self.hwnd, t.blur, radius as i32, r);
            // SAFETY: our own window. 0x10 = don't activate here.
            unsafe { SetWindowPos(self.hwnd, TOPMOST, r.l, r.t, w, h, 0x10) };
        }
        c.show(self.hwnd);
    }

    pub fn behind(&mut self, b: &crate::lens::Behind) {
        self.canvas.behind(b);
    }

    pub fn repaint(&mut self) {
        self.canvas.show(self.hwnd);
    }

    pub fn wheel(&mut self, by: isize, t: &Theme) {
        self.scroll_to(self.scroll.saturating_add_signed(by), self.geo(t).rows);
    }

    fn scroll_to(&mut self, to: usize, rows: usize) {
        if self.home() {
            return;
        }
        let rows = rows.max(1);
        self.scroll = to.min(self.items.len().saturating_sub(rows));
        if self.sel < self.items.len() {
            self.sel = self.sel.clamp(self.scroll, self.scroll + rows - 1);
        }
    }

    /// The scroll bar's handle, when not everything fits.
    fn thumb(&self, t: &Theme) -> Option<Rect> {
        let Geo { w, row, pad, head, rows, .. } = self.geo(t);
        let n = self.items.len();
        if n <= rows || self.home() {
            return None;
        }
        let track = rows as i32 * row;
        let len = (track * rows as i32 / n as i32).max(row);
        let y = pad + head + (track - len) * self.scroll as i32 / (n - rows) as i32;
        let edge = (3.0 * self.monitor.scale) as i32;
        Some(Rect::new(w - pad, y, pad - edge, len))
    }

    /// The mouse goes down: true when it took hold of the scroll bar.
    pub fn grab(&mut self, x: i32, y: i32, t: &Theme) -> bool {
        let Geo { row, pad, head, rows, .. } = self.geo(t);
        let Some(b) = self.thumb(t).filter(|b| x >= b.l && y >= pad + head && y < pad + head + rows as i32 * row) else { return false };
        // Outside the handle it jumps there first.
        self.scrolling = Some(if y >= b.t && y < b.b { y - b.t } else { b.h() / 2 });
        self.pull(y, t);
        true
    }

    pub fn pull(&mut self, y: i32, t: &Theme) {
        let Geo { row, pad, head, rows, .. } = self.geo(t);
        let (Some(hold), Some(b)) = (self.scrolling, self.thumb(t)) else { return };
        let n = self.items.len();
        let room = (rows as i32 * row - b.h()).max(1);
        let at = (y - hold - pad - head).clamp(0, room);
        self.scroll_to(((at * (n - rows) as i32 + room / 2) / room) as usize, rows);
    }

    /// Lights up the scroll bar. True when that changed.
    pub fn over_bar(&mut self, x: i32, t: &Theme) -> bool {
        let on = self.thumb(t).is_some_and(|b| x >= b.l);
        std::mem::replace(&mut self.on_bar, on) != on
    }

    /// The title of a window that stays: (on it, on its close button).
    pub fn on_title(&self, x: i32, y: i32, t: &Theme) -> (bool, bool) {
        let Geo { w, row, pad, head, .. } = self.geo(t);
        let on = self.keep && y < pad + head;
        (on, on && x >= w - pad - row)
    }

    pub fn move_to(&mut self, x: i32, y: i32) {
        self.place = Some((x, y));
        self.rect = Rect::new(x, y, self.rect.w(), self.rect.h());
        // SAFETY: our own window. 0x15 = keep size, order and focus.
        unsafe { SetWindowPos(self.hwnd, 0, x, y, 0, 0, 0x15) };
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether the arrow at the top left is under the mouse.
    pub fn on_back(&self, x: i32, y: i32, t: &Theme) -> bool {
        let Geo { row, pad, head, .. } = self.geo(t);
        head > 0 && self.can_go_back() && (0..pad + row + pad / 2).contains(&x) && (0..pad + head).contains(&y)
    }

    /// The row under the mouse, and which part of it.
    pub fn at(&self, x: i32, y: i32, t: &Theme) -> Option<(usize, Spot)> {
        let g = self.geo(t);
        let Geo { w, row, pad, head, .. } = g;
        for i in 0..self.foot.len() {
            if foot(i, &self.foot, w, self.rect.h(), row, pad).has(x, y) {
                return Some((self.items.len() + i, Spot::Row));
            }
        }
        if self.home() {
            let i = self.places(&g).iter().position(|r| r.is_some_and(|r| r.has(x, y)))?;
            return (!self.items[i].passive()).then_some((i, Spot::Row));
        }
        let y = y - pad - head;
        if y < 0 || x < pad + g.side || x >= w - pad {
            return None;
        }
        let i = (y / row) as usize;
        let shown = g.rows;
        let item = self.items.get(self.scroll + i).filter(|x| i < shown && !x.passive())?;
        let r = g.line(0);
        let k = control(r, self.monitor.scale);
        let spot = match &item.more {
            More::Arrows(_) if x >= k.r - row => Spot::More,
            More::Arrows(_) if x >= k.l && x < k.l + row => Spot::Less,
            More::Slider(f, _) if x >= track(*f, r, self.monitor.scale).l - row / 3 => Spot::Slide(self.along(*f, x, t)),
            // Between the buttons there is nothing.
            More::Play(..) => [Spot::Less, Spot::Row, Spot::More].into_iter().find(|b| {
                let b = player_button(r, *b, self.monitor.scale);
                x >= b.l && x < b.r
            })?,
            More::Pin(..) | More::Edit if x >= k.r - row => Spot::Pin,
            More::Dots(v) => Spot::Dot((0..v.len()).find(|n| dot(r, *n, self.monitor.scale).has(x, r.t))?),
            More::Keys(Caps::Set(_) | Caps::Changed(_)) if x >= k.r - row => Spot::Undo,
            _ => Spot::Row,
        };
        Some((self.scroll + i, spot))
    }

    /// How far along a slider the mouse is.
    pub fn along(&self, f: Field, x: i32, t: &Theme) -> f32 {
        let track = track(f, self.geo(t).line(0), self.monitor.scale);
        ((x - track.l) as f32 / track.w().max(1) as f32).clamp(0.0, 1.0)
    }
}

/// Place of a button below the rows. The last one sits at the right.
fn foot(i: usize, all: &[Foot], w: i32, h: i32, row: i32, pad: i32) -> Rect {
    let y = h - pad - row;
    if i + 1 == all.len() { Rect::new(w - pad - row, y, row, row) } else { Rect::new(pad, y, w - pad * 2 - row * 2, row) }
}

/// The nth colour in a row of them.
fn dot(r: Rect, n: usize, s: f32) -> Rect {
    Rect::new(r.l + (6.0 * s) as i32 + n as i32 * r.h(), r.t, r.h(), r.h())
}

/// The part of a row that holds its control.
fn control(r: Rect, s: f32) -> Rect {
    Rect { l: r.r - ((r.w() as f32 * 0.46).min(250.0 * s)) as i32, r: r.r - (4.0 * s) as i32, ..r }
}
/// Where a slider's knob can go.
fn track(f: Field, row: Rect, s: f32) -> Rect {
    let px = |n: f32| (n * s) as i32;
    if f == Field::Seek {
        // Between the two times.
        return Rect { l: row.l + px(64.0), r: row.r - px(64.0), ..row };
    }
    let k = control(row, s);
    Rect { l: k.l + px(6.0), r: k.r - px(56.0), ..k }
}
/// The three round buttons of the player, in the middle of their row.
fn player_button(r: Rect, which: Spot, s: f32) -> Rect {
    let (d, mid) = (r.h() - (2.0 * s) as i32, (r.l + r.r) / 2);
    let x = mid - d / 2 + match which { Spot::Less => -r.h() * 3 / 2, Spot::More => r.h() * 3 / 2, _ => 0 };
    Rect::new(x, r.t + (r.h() - d) / 2, d, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(page: Page, anchor: Option<(Rect, Side)>) -> Menu {
        let area = Rect::new(0, 0, 1920, 1080);
        Menu::new(0, Monitor { handle: 0, area, scale: 1.0 }, page, anchor)
    }

    #[test]
    fn dragging_an_edge_keeps_it_under_the_mouse() {
        let t = Theme::default();
        let button = Rect::new(1500, 0, 40, 40);
        for anchor in [None, Some((button, Side::Top)), Some((Rect::new(0, 500, 40, 40), Side::Left)), Some((Rect::new(1880, 20, 40, 40), Side::Right))] {
            let mut m = menu(Page::Settings, anchor);
            for (edge, x, y) in [(LEFT, 420, 0), (RIGHT, 1860, 0), (RIGHT | BOTTOM, 1840, 700)] {
                // An edge that is next to the bar can't be dragged.
                if matches!((anchor, edge & LEFT != 0), (Some((_, Side::Left)), true) | (Some((_, Side::Right)), false)) {
                    continue;
                }
                m.sizing = Some(edge);
                m.resize(Point { x, y }, &t);
                let g = m.geo(&t);
                let r = m.spot(g.w, g.h, &t);
                if edge & LEFT != 0 {
                    assert!((r.l - x).abs() <= 3, "{r:?} {x}");
                }
                if edge & RIGHT != 0 {
                    assert!((r.r - x).abs() <= 3, "{r:?} {x}");
                }
                if edge & BOTTOM != 0 {
                    // Whole rows only.
                    assert!((r.b - y).abs() <= g.row, "{r:?} {y}");
                }
            }
            // Never larger than the screen, never too small to use.
            let docked = matches!(anchor, Some((_, Side::Right)));
            let (free, wide, narrow) = if docked { (LEFT, -9000, 9000) } else { (RIGHT, 9000, 0) };
            m.sizing = Some(free | BOTTOM);
            m.resize(Point { x: wide, y: 9000 }, &t);
            let g = m.geo(&t);
            let r = m.spot(g.w, g.h, &t);
            assert!(r.l >= 0 && r.r <= 1920 && r.t >= 0 && r.b <= 1080, "{r:?}");
            m.sized(&t);
            assert_eq!(m.sizes[1].map(|s| s.1), Some(g.rows));
            m.sizing = Some(free | BOTTOM);
            m.resize(Point { x: narrow, y: 0 }, &t);
            assert!(m.sizes[1].is_some_and(|s| s.0 == 600 && s.1 == TABS.len()));
        }
    }

    #[test]
    fn the_front_page_fits_at_any_size() {
        let t = Theme::default();
        for size in [None, Some((360, 9)), Some((360, 30)), Some((900, 9)), Some((1800, 26))] {
            let mut m = menu(Page::Root, None);
            m.sizes[0] = size;
            let one = |more: More, act| Item::new("", "x", "", act).with(more);
            m.items = (0..14).map(|_| one(More::Tile, Act::Mixer)).chain((0..6).map(|_| one(More::Card, Act::Mixer))).collect();
            m.items.push(one(More::Note, Act::None));
            m.items.extend((0..3).map(|_| one(More::Button, Act::Mixer)));
            let g = m.geo(&t);
            let p: Vec<Rect> = m.places(&g).into_iter().flatten().collect();
            assert!(p.len() > 10, "{size:?} has tiles");
            for (i, a) in p.iter().enumerate() {
                assert!(a.l >= g.pad && a.r <= g.w - g.pad && a.t >= g.pad + g.head && a.b <= g.h - g.pad, "{size:?} {a:?}");
                assert!(p[..i].iter().all(|b| a.l >= b.r || b.l >= a.r || a.t >= b.b || b.t >= a.b), "{size:?} {i} {a:?}");
            }
            // The arrow keys reach the bottom and come back up.
            (0..30).for_each(|_| m.walk(0, 1, &t));
            assert!(m.items[m.sel].more == More::Button, "{size:?}");
            (0..30).for_each(|_| m.walk(0, -1, &t));
            assert!(m.items[m.sel].more == More::Tile);
            m.text = "x".into();
            assert!(!m.home());
        }
    }

    #[test]
    fn back_and_forward() {
        let t = Theme::default();
        let mut m = menu(Page::Root, None);
        assert!(!m.forward() && !m.leave() && !m.on_back(5, 5, &t));
        m.go(Page::Keys);
        m.text = "term".into();
        // The button leaves at once, Esc clears the text first.
        assert!(m.on_back(5, 5, &t) && !m.on_back(-1, -1, &t));
        assert!(m.leave() && m.page == Page::Root);
        assert!(m.forward() && m.page == Page::Keys && m.text == "term");
        assert!(m.go_back() && m.page == Page::Keys && m.go_back() && m.page == Page::Root);
        // Another way from here ends the old one.
        m.go(Page::Apps);
        assert!(!m.forward() && m.page == Page::Apps);
        m.leave();
        m.forget_ahead();
        assert!(!m.forward());
    }

    #[test]
    fn the_player_has_three_buttons_and_a_long_slider() {
        let t = Theme::default();
        let mut m = menu(Page::Music, Some((Rect::new(900, 0, 40, 40), Side::Top)));
        m.items = vec![Item::new("", "", "", Act::Mixer).with(More::Play(true, true, true)), Item::new("", "", "", Act::Change(Field::Seek)).with(More::Slider(Field::Seek, 0.0))];
        let g = m.geo(&t);
        let (a, b) = (g.line(0), g.line(1));
        for spot in [Spot::Less, Spot::Row, Spot::More] {
            let r = player_button(a, spot, 1.0);
            assert_eq!(m.at((r.l + r.r) / 2, (r.t + r.b) / 2, &t), Some((0, spot)));
        }
        assert_eq!(m.at(a.l + 4, a.t + 5, &t), None);
        let k = track(Field::Seek, b, 1.0);
        assert!(k.w() > b.w() / 2);
        assert_eq!(m.at((k.l + k.r) / 2, b.t + 5, &t), Some((1, Spot::Slide(0.5))));
    }

    #[test]
    fn only_settings_have_tabs() {
        let mut m = menu(Page::Root, None);
        assert!(!m.tabbed() && m.kind() == Some(0));
        m.go(Page::Keys);
        assert!(m.tabbed() && m.kind() == Some(1));
        // From tab to tab there is nothing to go back through.
        m.go(Page::Defaults);
        m.go(Page::Pick(Role::Music));
        assert!(m.tabbed());
        assert!(m.go_back() && m.page == Page::Defaults);
        m.go(Page::Pick(Role::Music));
        m.next_tab(1);
        assert!(m.page == Page::Windows && m.go_back() && m.page == Page::Root);
        // The menu of one part of the bar stays small.
        let small = menu(Page::Piece(0), Some((Rect::default(), Side::Top)));
        assert!(!small.tabbed() && small.kind().is_none() && small.edges(0, 0) == 0);
    }
}
