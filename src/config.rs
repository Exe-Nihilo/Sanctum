//! Settings of the shell itself: `~/.config/sanctum/config.json`.
//! Everything about looks lives in the shared theme instead.

use crate::{
    apps,
    layout::{self, Justify, Piece},
};
use kit::{ambience, keys};
use std::{fs, path::PathBuf};
use theme::json::Json;

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub name: String,
    /// What to start: a shortcut, program or `shell:AppsFolder\...` entry.
    pub open: String,
    /// Lower-case program path or app id, to match running windows.
    pub key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The edge of the screen the bar is at.
    pub side: Side,
    pub bar_height: i32,
    pub icon_size: i32,
    pub floating: bool,
    /// Fold away until the mouse stays at the edge of the screen.
    pub auto_hide: bool,
    /// How long the mouse has to stay there, in milliseconds.
    pub open_delay: i32,
    /// What is behind the sections.
    pub back: Backdrop,
    pub justify: Justify,
    /// White parts of app icons are see-through.
    pub cut_white: bool,
    pub long_date: bool,
    pub section_gap: i32,
    /// Room at both ends of the bar.
    pub end_padding: i32,
    pub layout: Vec<Piece>,
    /// Order of the app icons, by key.
    pub app_order: Vec<String>,
    /// Apps with an extra section, by key; the others are in the main one.
    pub app_groups: Vec<(String, u8)>,
    /// Programs whose tray icon stays on the bar instead of in the list.
    pub tray_on_bar: Vec<String>,
    pub all_monitors: bool,
    pub clock_24h: bool,
    pub replace_taskbar: bool,
    pub theme_windows: bool,
    pub theme_titles: bool,
    /// Once a day.
    pub look_for_updates: bool,
    /// Each background sound: how loud, and whether it plays with the rest.
    pub ambience: [(u8, bool); ambience::COUNT],
    pub ambience_volume: u8,
    /// Only counts for a restart of the shell; it never starts by itself.
    pub ambience_on: bool,
    pub theme_explorer: bool,
    /// Apps whose windows are see-through, by key, in percent.
    pub see_through: Vec<(String, u8)>,
    /// Opacity of windows that are neither focused nor under the mouse, in
    /// percent of their usual one, and the apps that are left out.
    pub rest: u8,
    pub never_fade: Vec<String>,
    /// Apps with a line icon the user chose: its name, or "logo".
    pub symbols: Vec<(String, String)>,
    /// Sanctum's own shortcuts. Missing or empty means none.
    pub keys: Vec<(Bind, String)>,
    /// Shortcuts of Windows that do something else: (usual keys, new keys).
    /// No new keys means it's off.
    pub windows_keys: Vec<(String, String)>,
    /// What the Windows key does when it's pressed alone.
    pub win_alone: Alone,
    /// The programs behind "terminal", "browser" and so on, where the user
    /// chose one.
    pub default_apps: Vec<(Role, App)>,
    /// Size of the main menu and of the settings, once they were changed:
    /// (width without scaling, rows).
    pub menu_sizes: [Option<(i32, usize)>; 2],
    pub pins: Option<Vec<Pin>>,
    /// How often each app was started, so favourites come first.
    pub used: Vec<(String, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// A program or `shell:AppsFolder\...` entry.
    pub open: String,
}

/// Kinds of programs that have a default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Terminal,
    Browser,
    Editor,
    Agent,
    Files,
    Music,
    Mail,
    Chat,
}

impl Role {
    /// Role, name in the settings file, name for people, icon, and names of
    /// apps to take when none was chosen, best first.
    pub const ALL: [(Self, &str, &str, &str, &[&str]); 8] = [
        (Self::Terminal, "terminal", "Terminal", "\u{E756}", &["Terminal", "Windows PowerShell"]),
        (Self::Browser, "browser", "Browser", "\u{E774}", &[]),
        (Self::Editor, "editor", "Code and text", "\u{E943}", &["Visual Studio Code", "Notepad"]),
        (Self::Agent, "agent", "AI agent", "\u{E99A}", &["Claude", "ChatGPT", "Codex", "Copilot"]),
        (Self::Files, "files", "Files", "\u{E8B7}", &["File Explorer"]),
        (Self::Music, "music", "Music", "\u{E8D6}", &["Spotify", "YouTube Music", "TIDAL", "Apple Music", "Media Player"]),
        (Self::Mail, "mail", "Mail", "\u{E715}", &["Outlook", "Thunderbird", "Mail"]),
        (Self::Chat, "chat", "Chat", "\u{E8BD}", &["Discord", "Slack", "Microsoft Teams"]),
    ];
    pub fn row(self) -> &'static (Self, &'static str, &'static str, &'static str, &'static [&'static str]) {
        Self::ALL.iter().find(|r| r.0 == self).unwrap_or(&Self::ALL[0])
    }
    pub fn label(self) -> &'static str {
        self.row().2
    }
}

/// What Sanctum's shortcuts can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bind {
    Menu,
    App(Role),
    Settings,
    Themes,
    Mixer,
    Power,
    CloseWindow,
    PinBar,
    /// Goes to a workspace, from 0.
    Desk(u8),
    /// Takes the window in front along.
    TakeTo(u8),
}

impl Bind {
    /// Bind, name in the settings file, name for people, icon.
    pub const ALL: [(Self, &str, &str, &str); 23] = [
        (Self::Menu, "menu", "Main menu", "\u{E71D}"),
        (Self::App(Role::Files), "files", "Files", "\u{E8B7}"),
        (Self::App(Role::Terminal), "terminal", "Terminal", "\u{E756}"),
        (Self::App(Role::Browser), "browser", "Browser", "\u{E774}"),
        (Self::App(Role::Editor), "editor", "Code and text", "\u{E943}"),
        (Self::App(Role::Agent), "agent", "AI agent", "\u{E99A}"),
        (Self::App(Role::Music), "music", "Music", "\u{E8D6}"),
        (Self::App(Role::Mail), "mail", "Mail", "\u{E715}"),
        (Self::App(Role::Chat), "chat", "Chat", "\u{E8BD}"),
        (Self::Settings, "settings", "Settings", "\u{E713}"),
        (Self::Themes, "themes", "Themes", "\u{E790}"),
        (Self::Mixer, "mixer", "Volume of each app", "\u{E9E9}"),
        (Self::Power, "power", "Power menu", "\u{E7E8}"),
        (Self::CloseWindow, "close_window", "Close the window in front", "\u{E711}"),
        (Self::PinBar, "pin_bar", "Pin or hide the bar", "\u{E718}"),
        (Self::Desk(0), "workspace_1", "Workspace 1", "\u{E7C4}"),
        (Self::Desk(1), "workspace_2", "Workspace 2", "\u{E7C4}"),
        (Self::Desk(2), "workspace_3", "Workspace 3", "\u{E7C4}"),
        (Self::Desk(3), "workspace_4", "Workspace 4", "\u{E7C4}"),
        (Self::TakeTo(0), "window_to_1", "Take the window to workspace 1", "\u{E8AB}"),
        (Self::TakeTo(1), "window_to_2", "Take the window to workspace 2", "\u{E8AB}"),
        (Self::TakeTo(2), "window_to_3", "Take the window to workspace 3", "\u{E8AB}"),
        (Self::TakeTo(3), "window_to_4", "Take the window to workspace 4", "\u{E8AB}"),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|b| b.0 == self).map_or("", |b| b.2)
    }
}

/// What the Windows key does alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alone {
    Start,
    Menu,
    Nothing,
}

impl Alone {
    pub const ALL: [(Self, &str, &str); 3] = [(Self::Start, "start", "Start menu"), (Self::Menu, "menu", "Sanctum menu"), (Self::Nothing, "nothing", "nothing")];
}

/// Shortcuts of Windows that can be changed: keys, and what they do. The first
/// list is about apps and tools, the second about windows and desktops.
pub const WINDOWS_KEYS: [&[(&str, &str)]; 2] = [
    &[
        ("Win+S", "Search"),
        ("Win+R", "Run"),
        ("Win+I", "Windows settings"),
        ("Win+X", "Quick links menu"),
        ("Win+A", "Quick settings"),
        ("Win+N", "Notifications"),
        ("Win+W", "Widgets"),
        ("Win+C", "Copilot"),
        ("Win+V", "Clipboard history"),
        ("Win+.", "Emoji"),
        ("Win+Shift+S", "Screenshot of an area"),
        ("Win+PrintScreen", "Save a screenshot"),
        ("Win+G", "Game Bar"),
        ("Win+H", "Voice typing"),
        ("Win+K", "Cast to a screen"),
        ("Win+P", "Choose the screens to use"),
        ("Win+U", "Accessibility settings"),
        ("Win+Plus", "Magnifier"),
        ("Ctrl+Shift+Esc", "Task Manager"),
    ],
    &[
        ("Win+Tab", "Task view"),
        ("Win+D", "Show the desktop"),
        ("Win+M", "Minimise everything"),
        ("Win+Home", "Minimise the other windows"),
        ("Win+Z", "Snap layouts"),
        ("Win+Left", "Snap left"),
        ("Win+Right", "Snap right"),
        ("Win+Up", "Maximise or snap up"),
        ("Win+Down", "Minimise or snap down"),
        ("Win+Shift+Left", "Move to the left monitor"),
        ("Win+Shift+Right", "Move to the right monitor"),
        ("Win+Ctrl+D", "New desktop"),
        ("Win+Ctrl+Left", "Desktop to the left"),
        ("Win+Ctrl+Right", "Desktop to the right"),
        ("Win+Ctrl+F4", "Close this desktop"),
        ("Alt+F4", "Close the window"),
    ],
];

pub fn windows_key(keys: &str) -> Option<&'static str> {
    WINDOWS_KEYS.iter().flat_map(|l| l.iter()).find(|k| k.0 == keys).map(|k| k.1)
}

/// An edge of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Bottom,
    Top,
    Left,
    Right,
}

impl Side {
    /// Value, name in the settings file, name for people.
    pub const ALL: [(Self, &str, &str); 4] = [(Self::Bottom, "bottom", "bottom"), (Self::Top, "top", "top"), (Self::Left, "left", "left"), (Self::Right, "right", "right")];

    /// Whether a bar there runs from top to bottom.
    pub fn upright(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    /// An arrow towards it.
    pub fn arrow(self) -> &'static str {
        match self {
            Self::Bottom => "\u{E74B}",
            Self::Top => "\u{E74A}",
            Self::Left => "\u{E72B}",
            Self::Right => "\u{E72A}",
        }
    }
}

/// What is behind the sections of the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backdrop {
    /// One quiet bar when it's pinned, only the sections when it hides.
    Auto,
    Sections,
    Bar,
}

impl Backdrop {
    /// Value, name in the settings file, name for people.
    pub const ALL: [(Self, &str, &str); 3] = [(Self::Auto, "auto", "automatic"), (Self::Sections, "sections", "sections"), (Self::Bar, "bar", "whole bar")];
}

/// The one after or before this one in a list of choices.
pub fn next<T: Copy + PartialEq>(now: T, all: &[(T, &str, &str)], by: isize) -> T {
    let at = all.iter().position(|a| a.0 == now).unwrap_or(0) as isize;
    all[(at + by).rem_euclid(all.len() as isize) as usize].0
}
pub fn name<T: Copy + PartialEq>(now: T, all: &[(T, &'static str, &str)]) -> &'static str {
    all.iter().find(|a| a.0 == now).map_or("", |a| a.1)
}
pub fn label<T: Copy + PartialEq>(now: T, all: &[(T, &str, &'static str)]) -> &'static str {
    all.iter().find(|a| a.0 == now).map_or("", |a| a.2)
}

impl Default for Config {
    fn default() -> Self {
        Self { side: Side::Bottom, bar_height: 36, icon_size: 20, floating: false, auto_hide: false, open_delay: 250, back: Backdrop::Auto, justify: Justify::Spaces, long_date: false, cut_white: true, section_gap: 8, end_padding: 12, layout: layout::PRESETS[0].1.to_vec(), app_order: vec![], app_groups: vec![], tray_on_bar: vec![], all_monitors: true, clock_24h: false, replace_taskbar: true, theme_windows: true, theme_titles: true, look_for_updates: true, ambience: std::array::from_fn(|n| (ambience::SOUNDS[n].3, ["rain", "thunder", "fire"].contains(&ambience::SOUNDS[n].0))), ambience_volume: 60, ambience_on: false, theme_explorer: false, see_through: vec![], rest: 100, never_fade: vec![], symbols: vec![], keys: vec![(Bind::Menu, "Win+Enter".into()), (Bind::App(Role::Files), "Win+E".into()), (Bind::Desk(0), "Win+1".into()), (Bind::Desk(1), "Win+2".into()), (Bind::Desk(2), "Win+3".into()), (Bind::Desk(3), "Win+4".into()), (Bind::TakeTo(0), "Win+Shift+1".into()), (Bind::TakeTo(1), "Win+Shift+2".into()), (Bind::TakeTo(2), "Win+Shift+3".into()), (Bind::TakeTo(3), "Win+Shift+4".into())], windows_keys: vec![], win_alone: Alone::Start, default_apps: vec![], menu_sizes: [None; 2], pins: None, used: vec![] }
    }
}

pub fn dir() -> PathBuf {
    std::env::var_os("SANCTUM_CONFIG").map(PathBuf::from).unwrap_or_else(|| theme::home().join(".config").join("sanctum"))
}

impl Config {
    /// One background from end to end.
    pub fn strip(&self) -> bool {
        self.back == Backdrop::Bar || (self.back == Backdrop::Auto && !self.auto_hide)
    }

    /// The keys of one of our shortcuts, empty for none.
    pub fn key(&self, b: Bind) -> &str {
        self.keys.iter().find(|k| k.0 == b).map_or("", |k| &k.1)
    }

    /// Gives a shortcut to `b`. Returns whose it was.
    pub fn set_key(&mut self, b: Bind, keys: &str) -> Option<Bind> {
        let old = self.keys.iter().find(|k| !keys.is_empty() && k.1 == keys && k.0 != b).map(|k| k.0);
        self.keys.retain(|k| k.0 != b && Some(k.0) != old);
        if !keys.is_empty() {
            self.keys.push((b, keys.into()));
        }
        self.keys.sort_by_key(|k| Bind::ALL.iter().position(|b| b.0 == k.0));
        old
    }

    /// Changes one of Windows' shortcuts: new keys, none, or None for as usual.
    pub fn set_windows_key(&mut self, usual: &str, keys: Option<&str>) {
        self.windows_keys.retain(|k| k.0 != usual);
        if let Some(k) = keys.filter(|k| *k != usual) {
            self.windows_keys.push((usual.into(), k.into()));
        }
    }

    /// Everything to listen for. The first match counts, so Sanctum's own
    /// shortcuts come before Windows'.
    pub fn key_table(&self) -> Vec<(u32, u32, keys::Do)> {
        let mut v = vec![];
        let mut add = |k: &str, d| v.extend(keys::parse(k).map(|(m, k)| (m, k, d)));
        for (b, k) in &self.keys {
            add(k, keys::Do::Tell(Bind::ALL.iter().position(|x| x.0 == *b).unwrap_or(0)));
        }
        for (usual, new) in &self.windows_keys {
            if let Some((m, k)) = keys::parse(usual) {
                add(new, keys::Do::Press(m, k));
            }
        }
        for (usual, _) in &self.windows_keys {
            add(usual, keys::Do::Nothing);
        }
        v
    }

    pub fn default_app(&self, r: Role) -> Option<&App> {
        self.default_apps.iter().find(|d| d.0 == r).map(|d| &d.1)
    }

    /// The section an app's icon is in: 0 for the main one, also when its own
    /// one is not on the bar.
    pub fn group(&self, key: &str) -> u8 {
        self.app_groups.iter().find(|g| g.0 == key).map(|g| g.1).filter(|g| self.layout.contains(&Piece::Group(*g))).unwrap_or(0)
    }

    /// How loud each background sound is right now. Even steps on the slider
    /// sound like even steps this way.
    pub fn mix(&self) -> ambience::Mix {
        let gain = |p: u8| (p as f32 / 100.0).powf(1.7);
        std::array::from_fn(|n| match self.ambience[n] {
            (v, true) if self.ambience_on => gain(v) * gain(self.ambience_volume) * 3.0,
            _ => 0.0,
        })
    }

    /// How solid an app's windows are, in percent.
    pub fn opacity(&self, key: &str) -> u8 {
        self.see_through.iter().find(|a| a.0 == key).map_or(100, |a| a.1)
    }
    pub fn set_opacity(&mut self, key: &str, percent: u8) {
        self.see_through.retain(|a| a.0 != key);
        if percent < 100 {
            self.see_through.push((key.into(), percent.max(30)));
        }
    }

    /// Drops extra app sections that have no apps, and the other way round.
    pub fn tidy_groups(&mut self) {
        let l = std::mem::take(&mut self.layout);
        self.app_groups.retain(|g| l.contains(&Piece::Group(g.1)));
        let l: Vec<Piece> = l.into_iter().filter(|p| if let Piece::Group(n) = p { self.app_groups.iter().any(|g| g.1 == *n) } else { true }).collect();
        self.layout = layout::tidy(&l);
    }

    pub fn from_json(j: &Json) -> Self {
        let d = Self::default();
        let b = |a: &str, k: &str, d: bool| j.get(a).get(k).bool().unwrap_or(d);
        let n = |a: &str, k: &str, d: i32, lo: f64, hi: f64| j.get(a).get(k).float().map_or(d, |v| v.clamp(lo, hi) as i32);
        let s = |j: &Json, k: &str| j.get(k).str().unwrap_or("").to_owned();
        let text = |j: &Json| j.str().map(str::to_owned);
        let obj = |j: &Json| if let Json::Obj(v) = j { v.clone() } else { vec![] };
        // Shortcuts from before they had a page of their own.
        let old = |b: Bind| match b {
            Bind::Menu => text(j.get("menu").get("hotkey")),
            Bind::App(Role::Files) if j.get("files").get("win_e").bool() == Some(false) => Some(String::new()),
            _ => None,
        };
        let mut default_apps: Vec<(Role, App)> = Role::ALL.iter().map(|r| (r.0, j.get("default_apps").get(r.1))).map(|(r, a)| (r, App { name: s(a, "name"), open: s(a, "open") })).filter(|a| !a.1.open.is_empty()).collect();
        if let Some(p) = j.get("files").get("program").str().filter(|p| !p.is_empty() && !default_apps.iter().any(|a| a.0 == Role::Files)) {
            default_apps.push((Role::Files, App { name: apps::file_name(p), open: p.to_owned() }));
        }
        let size = |k: &str| {
            let v = j.get("menu").get(k).arr();
            Some((v.first()?.float()? as i32, v.get(1)?.num()?)).filter(|v| v.0 > 0 && v.1 > 0)
        };
        let list = |k: &str| j.get("bar").get(k).arr().iter().filter_map(|v| v.str().map(str::to_owned)).collect::<Vec<_>>();
        fn choice<T: Copy>(j: &Json, k: &str, all: &[(T, &str, &str)]) -> T {
            all.iter().find(|a| Some(a.1) == j.get("bar").get(k).str()).unwrap_or(&all[0]).0
        }
        Self {
            side: choice(j, "position", &Side::ALL),
            bar_height: n("bar", "height", d.bar_height, 24.0, 80.0),
            icon_size: n("bar", "icon_size", d.icon_size, 12.0, 64.0),
            floating: b("bar", "floating", d.floating),
            auto_hide: b("bar", "auto_hide", d.auto_hide),
            open_delay: n("bar", "open_delay", d.open_delay, 0.0, 1000.0),
            back: choice(j, "backdrop", &Backdrop::ALL),
            justify: choice(j, "justify", &Justify::ALL),
            cut_white: b("bar", "cut_white_from_icons", d.cut_white),
            long_date: b("bar", "long_date", d.long_date),
            section_gap: n("bar", "section_gap", d.section_gap, 0.0, 60.0),
            end_padding: n("bar", "end_padding", d.end_padding, 0.0, 200.0),
            layout: match j.get("bar").get("layout") {
                Json::Arr(v) => layout::tidy(&v.iter().filter_map(|p| Piece::parse(p.str()?)).collect::<Vec<_>>()),
                _ => d.layout.clone(),
            },
            app_order: list("app_order").iter().map(|k| apps::stable(k)).collect(),
            app_groups: obj(j.get("bar").get("app_sections")).iter().filter_map(|(k, v)| Some((apps::stable(k), v.num()? as u8))).collect(),
            tray_on_bar: list("tray_on_bar"),
            all_monitors: b("bar", "all_monitors", d.all_monitors),
            clock_24h: b("bar", "clock_24h", d.clock_24h),
            replace_taskbar: b("windows", "replace_taskbar", d.replace_taskbar),
            theme_windows: b("windows", "theme_window_borders", d.theme_windows),
            ambience: std::array::from_fn(|n| {
                let a = j.get("ambience").get(ambience::SOUNDS[n].0);
                (a.get("volume").float().map_or(d.ambience[n].0, |v| v.clamp(0.0, 100.0) as u8), a.get("on").bool().unwrap_or(d.ambience[n].1))
            }),
            ambience_volume: n("ambience", "volume", d.ambience_volume as i32, 0.0, 100.0) as u8,
            ambience_on: b("ambience", "on", false),
            look_for_updates: b("updates", "look_for_updates", d.look_for_updates),
            theme_titles: b("windows", "theme_title_bars", d.theme_titles),
            rest: n("windows", "unused_opacity", d.rest as i32, 30.0, 100.0) as u8,
            symbols: obj(j.get("bar").get("app_symbols")).iter().filter_map(|(k, v)| Some((apps::stable(k), v.str()?.to_owned()))).collect(),
            never_fade: j.get("windows").get("never_fade").arr().iter().filter_map(|k| k.str().map(apps::stable)).collect(),
            see_through: obj(j.get("windows").get("app_opacity")).iter().filter_map(|(k, v)| Some((apps::stable(k), v.float()?.clamp(30.0, 100.0) as u8))).filter(|a| a.1 < 100).collect(),
            theme_explorer: b("windows", "theme_explorer", d.theme_explorer),
            keys: Bind::ALL.iter().filter_map(|b| Some((b.0, text(j.get("keys").get(b.1)).or_else(|| old(b.0)).unwrap_or_else(|| d.key(b.0).into())))).filter(|k| !k.1.is_empty()).collect(),
            windows_keys: obj(j.get("windows_keys")).iter().filter(|k| windows_key(&k.0).is_some()).filter_map(|(k, v)| Some((k.clone(), text(v)?))).collect(),
            win_alone: Alone::ALL.iter().find(|a| Some(a.1) == j.get("windows").get("windows_key_alone").str()).unwrap_or(&Alone::ALL[0]).0,
            default_apps,
            menu_sizes: [size("size"), size("settings_size")],
            pins: match j.get("pins") {
                Json::Arr(v) => Some(v.iter().map(|p| Pin { name: s(p, "name"), open: s(p, "open"), key: apps::stable(&s(p, "key")) }).filter(|p| !p.open.is_empty()).collect()),
                _ => None,
            },
            used: match j.get("used") {
                Json::Obj(v) => v.iter().filter_map(|(k, v)| Some((k.clone(), v.num()?))).collect(),
                _ => vec![],
            },
        }
    }

    pub fn to_json(&self) -> Json {
        let mut j = Json::Null;
        for b in Bind::ALL {
            j.set(&["keys", b.1], self.key(b.0).into());
        }
        for (k, v) in &self.windows_keys {
            j.set(&["windows_keys", k], v.as_str().into());
        }
        for (r, a) in &self.default_apps {
            j.set(&["default_apps", r.row().1], theme::json::obj([("name", a.name.as_str().into()), ("open", a.open.as_str().into())]));
        }
        for (k, s) in ["size", "settings_size"].iter().zip(self.menu_sizes) {
            if let Some((w, rows)) = s {
                j.set(&["menu", k], Json::Arr(vec![(w as f64).into(), (rows as f64).into()]));
            }
        }
        j.set(&["bar", "position"], name(self.side, &Side::ALL).into());
        j.set(&["bar", "height"], (self.bar_height as f64).into());
        j.set(&["bar", "icon_size"], (self.icon_size as f64).into());
        j.set(&["bar", "floating"], self.floating.into());
        let list = |v: &[String]| Json::Arr(v.iter().map(|s| s.as_str().into()).collect());
        j.set(&["bar", "auto_hide"], self.auto_hide.into());
        j.set(&["bar", "open_delay"], (self.open_delay as f64).into());
        j.set(&["bar", "backdrop"], name(self.back, &Backdrop::ALL).into());
        j.set(&["bar", "justify"], name(self.justify, &Justify::ALL).into());
        j.set(&["bar", "cut_white_from_icons"], self.cut_white.into());
        j.set(&["bar", "long_date"], self.long_date.into());
        j.set(&["bar", "section_gap"], (self.section_gap as f64).into());
        j.set(&["bar", "end_padding"], (self.end_padding as f64).into());
        j.set(&["bar", "layout"], Json::Arr(self.layout.iter().map(|p| p.id().into()).collect()));
        j.set(&["bar", "app_order"], list(&self.app_order));
        j.set(&["bar", "app_sections"], Json::Obj(self.app_groups.iter().map(|(k, n)| (k.clone(), (*n as f64).into())).collect()));
        j.set(&["bar", "tray_on_bar"], list(&self.tray_on_bar));
        j.set(&["bar", "all_monitors"], self.all_monitors.into());
        j.set(&["bar", "clock_24h"], self.clock_24h.into());
        j.set(&["windows", "replace_taskbar"], self.replace_taskbar.into());
        j.set(&["windows", "windows_key_alone"], name(self.win_alone, &Alone::ALL).into());
        j.set(&["windows", "theme_window_borders"], self.theme_windows.into());
        j.set(&["ambience", "on"], self.ambience_on.into());
        j.set(&["ambience", "volume"], (self.ambience_volume as f64).into());
        for (s, (volume, on)) in ambience::SOUNDS.iter().zip(self.ambience) {
            j.set(&["ambience", s.0], theme::json::obj([("volume", (volume as f64).into()), ("on", on.into())]));
        }
        j.set(&["updates", "look_for_updates"], self.look_for_updates.into());
        j.set(&["windows", "theme_title_bars"], self.theme_titles.into());
        j.set(&["bar", "app_symbols"], Json::Obj(self.symbols.iter().map(|(k, n)| (k.clone(), n.as_str().into())).collect()));
        j.set(&["windows", "unused_opacity"], (self.rest as f64).into());
        j.set(&["windows", "never_fade"], Json::Arr(self.never_fade.iter().map(|k| k.as_str().into()).collect()));
        j.set(&["windows", "app_opacity"], Json::Obj(self.see_through.iter().map(|(k, n)| (k.clone(), (*n as f64).into())).collect()));
        j.set(&["windows", "theme_explorer"], self.theme_explorer.into());
        if let Some(p) = &self.pins {
            let one = |p: &Pin| theme::json::obj([("name", p.name.as_str().into()), ("open", p.open.as_str().into()), ("key", p.key.as_str().into())]);
            j.set(&["pins"], Json::Arr(p.iter().map(one).collect()));
        }
        j.set(&["used"], Json::Obj(self.used.iter().map(|(k, n)| (k.clone(), (*n).into())).collect()));
        j
    }

    /// A file with a mistake in it is reported and left alone.
    pub fn load() -> Result<Self, String> {
        let file = dir().join("config.json");
        match fs::read_to_string(&file) {
            Ok(s) => Json::parse(s.trim_start_matches('\u{feff}')).map(|j| Self::from_json(&j)).ok_or(format!("{} has a mistake in it", file.display())),
            Err(_) => Ok(Self::default()),
        }
    }
    pub fn save(&self) {
        let _ = theme::write(&dir().join("config.json"), &self.to_json().pretty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let c = Config { pins: Some(vec![Pin { name: "A \"b\"".into(), open: "C:\\x.lnk".into(), key: "c:\\x.exe".into() }]), used: vec![("x".into(), 3)], end_padding: 34, rest: 85, never_fade: vec!["c:\\v.exe".into()], symbols: vec![("c:\\v.exe".into(), "Star".into())], side: Side::Left, auto_hide: true, open_delay: 400, back: Backdrop::Bar, justify: Justify::Spread, layout: vec![Piece::Power, Piece::Edge, Piece::Space, Piece::Gap], app_order: vec!["b".into()], app_groups: vec![("c:\\x.exe".into(), 2)], windows_keys: vec![("Win+D".into(), "".into()), ("Win+M".into(), "Win+Q".into())], win_alone: Alone::Menu, theme_titles: false, ambience: [(33, true); ambience::COUNT], ambience_volume: 5, ambience_on: true, see_through: vec![("c:\\x.exe".into(), 80)], default_apps: vec![(Role::Music, App { name: "M".into(), open: "m".into() })], menu_sizes: [None, Some((900, 12))], ..Default::default() };
        assert_eq!(Config::from_json(&Json::parse(&c.to_json().pretty()).unwrap()), c);
        assert_eq!(Config::from_json(&Json::Null), Config::default());
    }

    #[test]
    fn older_settings_keep_their_meaning() {
        let c = Config::from_json(&Json::parse(r#"{"menu": {"hotkey": "Alt+Space"}, "files": {"win_e": false, "program": "C:\\x\\Total.exe"}}"#).unwrap());
        assert_eq!((c.key(Bind::Menu), c.key(Bind::App(Role::Files))), ("Alt+Space", ""));
        assert_eq!(c.default_app(Role::Files).map(|a| a.name.as_str()), Some("Total"));
        assert_eq!(Config::from_json(&Json::parse(r#"{"files": {"win_e": true}}"#).unwrap()).key(Bind::App(Role::Files)), "Win+E");
        // Turned off in the new way: stays off.
        let mut c = Config::default();
        c.set_key(Bind::App(Role::Files), "");
        assert_eq!(Config::from_json(&Json::parse(&c.to_json().pretty()).unwrap()), c);
    }

    #[test]
    fn every_shortcut_has_one_owner() {
        use keys::Do;
        let mut c = Config::default();
        assert_eq!(c.set_key(Bind::Settings, "Win+E"), Some(Bind::App(Role::Files)));
        assert_eq!((c.key(Bind::Settings), c.key(Bind::App(Role::Files))), ("Win+E", ""));
        c.set_windows_key("Win+D", Some("Win+Q"));
        c.set_windows_key("Win+G", Some(""));
        c.set_windows_key("Win+M", Some("Win+M"));
        let t = c.key_table();
        assert_eq!(t.len(), 13);
        assert!(t.contains(&(8, 0x51, Do::Press(8, 0x44))) && t.contains(&(8, 0x44, Do::Nothing)) && t.contains(&(8, 0x47, Do::Nothing)));
        c.set_windows_key("Win+D", None);
        assert_eq!(c.windows_keys.len(), 1);
        for (k, _) in WINDOWS_KEYS.concat() {
            let (m, n) = keys::parse(k).expect(k);
            assert_eq!(keys::name(m, n).as_deref(), Some(k));
        }
    }

    #[test]
    fn app_sections_come_and_go_with_their_apps() {
        let mut c = Config { layout: vec![Piece::Apps, Piece::Edge, Piece::Group(1), Piece::Edge, Piece::Group(2)], app_groups: vec![("a".into(), 1), ("b".into(), 3)], ..Default::default() };
        assert_eq!((c.group("a"), c.group("b"), c.group("c")), (1, 0, 0));
        c.tidy_groups();
        assert_eq!((c.layout, c.app_groups), (vec![Piece::Apps, Piece::Edge, Piece::Group(1)], vec![("a".to_string(), 1)]));
    }
}
