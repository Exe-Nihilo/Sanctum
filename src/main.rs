//! Sanctum: a themed taskbar and launcher for Windows.
//!
//!   sanctum             run the shell
//!   sanctum --preview   show it without changing anything in Windows
//!   sanctum --restore   undo every change made to Windows
//!   sanctum --trial     starts a new version and watches it (see updates.rs)

#![windows_subsystem = "windows"]

mod apps;
mod bar;
mod calendar;
mod config;
mod desktop;
mod layout;
mod menu;
mod perf;
mod tray;
mod update;
mod updates;

use bar::{Bar, Carry, Hit, Status, Tip, View};
use config::{Alone, App, Backdrop, Bind, Config, Pin, Role, Side};
use kit::{
    ambience, desks, fileops, keys, lens, media, net, sound, symbols,
    gfx::{self, Icons, Source},
    sound::Volume,
    win::{self, *},
};
use layout::{Justify, Land, Piece};
use menu::{Act, Caps, Day, Field, Foot, Icon, Item, Key, Menu, More, Page, Power, Spot, Toggle};
use std::{
    collections::HashMap,
    cell::RefCell,
    collections::VecDeque,
    os::windows::process::CommandExt,
    process::Command,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant, SystemTime as Clock},
};
use theme::{Blur, IconStyle, Live, Rgb, Slot, Store, Theme};

enum Ev {
    /// Time to look where the mouse is.
    Mouse,
    Move(H, i32, i32),
    Leave(H),
    Down(H, i32, i32),
    Click(H, Button, i32, i32),
    Wheel(H, i32),
    /// A side button of the mouse; true for forward.
    Side(H, bool),
    Key(u32),
    Char(char),
    /// One of our shortcuts, by its place in `Bind::ALL`.
    Bind(usize),
    /// The keys pressed for a shortcut that is being changed.
    Caught(u32, u32),
    Tick,
    /// The music plays: time to look how loud it is.
    Beat,
    Rest,
    Foreground(H),
    Inactive(H),
    Paint(H),
    Screens,
    Tray(Vec<u8>),
    TaskbarShown,
    /// A right-click menu of any program opened.
    Popup(H),
    Quit,
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Left,
    Double,
    Middle,
    Right,
}

thread_local! {
    /// The mouse pointer over our menu.
    static POINTER: std::cell::Cell<usize> = const { std::cell::Cell::new(ARROW) };
    /// Windows can call back at any moment, even in the middle of our own
    /// code. So callbacks only leave a note here and the main loop does the work.
    static EVENTS: RefCell<VecDeque<Ev>> = RefCell::default();
    static TASKBAR_CREATED: u32 = register_message("TaskbarCreated");
}

const WAKE: u32 = 0x8001;
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn note(w: H, e: Ev) {
    EVENTS.with_borrow_mut(|q| q.push_back(e));
    // SAFETY: wakes the loop when Windows called us directly.
    unsafe { PostMessageW(w, WAKE, 0, 0) };
}

extern "system" fn window_proc(w: H, m: u32, wp: usize, lp: isize) -> isize {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    let e = match m {
        0x0200 => Ev::Move(w, x, y),
        0x02A3 => Ev::Leave(w),
        0x0201 => Ev::Down(w, x, y),
        0x0202 => Ev::Click(w, Button::Left, x, y),
        0x0203 => {
            // The second press of a double click is a press like any other.
            note(w, Ev::Down(w, x, y));
            Ev::Click(w, Button::Double, x, y)
        }
        0x0205 => Ev::Click(w, Button::Right, x, y),
        0x0208 => Ev::Click(w, Button::Middle, x, y),
        0x020B | 0x020D => {
            note(w, Ev::Side(w, wp >> 16 == 2));
            return 1;
        }
        // Handled when it went down.
        0x020C => return 1,
        0x020A => Ev::Wheel(w, ((wp >> 16) as i16 as i32).signum()),
        0x0100 | 0x0104 => Ev::Key(wp as u32),
        0x0102 => match char::from_u32(wp as u32) {
            Some(c) => Ev::Char(c),
            None => return 0,
        },
        0x0312 => Ev::Bind(wp.wrapping_sub(1)),
        keys::TOLD => Ev::Bind(wp),
        keys::CAUGHT => Ev::Caught(wp as u32, lp as u32),
        0x0020 if lp as u16 == 1 && POINTER.get() != ARROW => {
            pointer(POINTER.get());
            return 1;
        }
        0x0113 if wp == 2 => Ev::Mouse,
        0x0113 if wp == 3 => Ev::Beat,
        0x0113 if wp == 4 => Ev::Rest,
        0x0113 => Ev::Tick,
        0x0006 if wp as u16 == 0 => Ev::Inactive(w),
        0x000F => {
            // SAFETY: marks our window as painted; the loop draws it.
            unsafe { ValidateRect(w, std::ptr::null()) };
            Ev::Paint(w)
        }
        0x007E | 0x02E0 => Ev::Screens,
        // The bar takes clicks without taking the keyboard away.
        0x0021 if class(w) == "SanctumBar" => return 3,
        0x0014 => return 1,
        0x0010 => Ev::Quit,
        m if TASKBAR_CREATED.with(|t| *t) == m => Ev::TaskbarShown,
        // SAFETY: the default for everything else.
        _ => return unsafe { DefWindowProcW(w, m, wp, lp) },
    };
    note(w, e);
    0
}

/// Stands in for Explorer's taskbar and passes everything on to it.
extern "system" fn tray_proc(w: H, m: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: for WM_COPYDATA Windows guarantees `size` readable bytes.
    unsafe {
        if m != 0x4A {
            // A close request must not remove the window.
            return if m == 0x10 { 0 } else { DefWindowProcW(w, m, wp, lp) };
        }
        let d = &*(lp as *const CopyData);
        let mut out = 0;
        if let Some(real) = desktop::explorer_tray() {
            SendMessageTimeoutW(real, m, wp, lp, 2, 1000, &mut out);
        }
        if d.kind == 1 && !d.data.is_null() {
            note(w, Ev::Tray(std::slice::from_raw_parts(d.data, d.size as usize).to_vec()));
            return 1;
        }
        out as isize
    }
}

extern "system" fn hook(_: H, event: u32, w: H, object: i32, _: i32, _: u32, _: u32) {
    if event != 3 {
        // Something was shown. Only Explorer's taskbar is of interest.
        if object == 0 && desktop::is_taskbar(w) {
            note(0, Ev::TaskbarShown);
        } else if object == 0 && desktop::is_popup(w) {
            note(0, Ev::Popup(w));
        }
        return;
    }
    note(0, Ev::Foreground(w));
}

/// Mouse button held on the bar: which bar, what, since where.
struct Held {
    bar: usize,
    hit: Hit,
    from: i32,
    moved: bool,
}

/// Where something dragged on the bar would land.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Tray(usize),
    /// Before this piece of the layout.
    Piece(usize, Land),
    /// In an app section, before the nth icon there.
    Apps(u8, usize),
    /// On the number of a workspace.
    Desk(usize),
}

struct Shell {
    cfg: Config,
    live: Live,
    /// Show things only; change nothing in Windows.
    preview: bool,
    bars: Vec<Bar>,
    menu: Option<Menu>,
    /// The volume window for single apps. It stays while menus come and go.
    mixer: Option<Menu>,
    app_sounds: Vec<sound::AppSound>,
    outputs: Vec<sound::Output>,
    outputs_open: bool,
    mic: Option<(u32, bool)>,
    net: net::Net,
    /// Where a test script says the mouse is.
    pretend: Option<Point>,
    /// Windows that fade when they aren't in use, the one under the mouse and
    /// since when, and for tests the only program that may be faded.
    fading: Vec<Fading>,
    over: (H, Instant),
    only: Option<u32>,
    /// A test script wants the bar to take its room for real.
    real_room: bool,
    /// The screens the bars were made for.
    screens: (Vec<Monitor>, bool),
    /// The window in use has its screen for itself, so no edge.
    active_whole: bool,
    menu_closed: Instant,
    tip: Option<Tip>,
    /// What the mouse rested on at the last look.
    rested: Option<(usize, Hit)>,
    held: Option<Held>,
    /// When the mouse was last on the bar.
    near: Instant,
    meter: perf::Meter,
    desks: desks::Switch,
    icons: Icons,
    windows: apps::Windows,
    slots: Vec<apps::Slot>,
    tray: tray::Tray,
    tray_window: H,
    status: Status,
    active: H,
    title: String,
    notice: Option<(String, Instant)>,
    apps: Vec<(String, String)>,
    apps_from: Receiver<Vec<(String, String)>>,
    /// What Windows opens web pages with.
    browser: Option<App>,
    /// The shortcut that waits for its new keys.
    listening: Option<Key>,
    /// Which lists of Windows' shortcuts are open.
    folds: [bool; 2],
    /// Only there once something shows music.
    media: Option<media::Media>,
    playing: media::State,
    /// Where the place in the song is being dragged to.
    seeking: Option<f32>,
    beating: bool,
    ambience: ambience::Ambience,
    plans: Vec<(String, String, bool)>,
    theme_edited: Option<Clock>,
    /// The theme as it was when its editor was opened.
    before: Option<Theme>,
    /// The colour being changed as hue, saturation and brightness: grey has no
    /// hue of its own, but the slider has to stay where it is.
    shade: (Slot, [f32; 3]),
    /// When to restyle Explorer. Delayed, so dragging a value stays smooth.
    explorer_due: Option<Instant>,
    explorer_done: String,
    update: update::Update,
    updates: ::update::Updates,
    /// Processes that must end before a new copy can take over.
    guards: Vec<u32>,
    problems: Receiver<String>,
    problems_to: std::sync::mpsc::Sender<String>,
    ticks: u32,
    script: VecDeque<String>,
    script_at: Instant,
    old_taskbar: Option<usize>,
}

fn hidden(program: &str) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(0x0800_0000);
    c
}

/// (id, name, in use) from `powercfg /list`, in any display language.
fn parse_plans(s: &str) -> Vec<(String, String, bool)> {
    s.lines()
        .filter_map(|l| {
            let id = l.split_whitespace().find(|w| w.len() == 36 && w.matches('-').count() == 4)?;
            let name = l.split_once('(')?.1.rsplit_once(')')?.0;
            Some((id.to_owned(), name.to_owned(), l.trim_end().ends_with('*')))
        })
        .collect()
}

fn list_apps() -> Receiver<Vec<(String, String)>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // SAFETY: each thread that uses COM has to start it.
        unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
        let mut v = start_apps();
        v.sort_by_key(|a| a.0.to_lowercase());
        v.dedup();
        let _ = tx.send(v);
    });
    rx
}

impl Shell {
    fn new(preview: bool, script: &str) -> Self {
        let store = Store::new();
        let seeded = store.seed();
        let mut notice = None;
        let mut cfg = Config::load().unwrap_or_else(|e| {
            notice = Some((e, Instant::now()));
            // Keeps the broken file: nothing is saved over it below.
            Config { pins: Some(apps::windows_pins()), ..Default::default() }
        });
        if let Err(e) = seeded {
            notice = Some((format!("Can't write the theme folder: {e}"), Instant::now()));
        }
        if cfg.pins.is_none() {
            cfg.pins = Some(apps::windows_pins());
            cfg.save();
        }
        let (problems_to, problems) = channel();
        Self {
            cfg,
            live: Live::start(store),
            preview,
            bars: vec![],
            menu: None,
            mixer: None,
            pretend: None,
            fading: vec![],
            over: (0, Instant::now()),
            only: None,
            real_room: false,
            app_sounds: vec![],
            outputs: vec![],
            outputs_open: false,
            mic: None,
            net: net::Net::default(),
            screens: (vec![], false),
            active_whole: false,
            menu_closed: Instant::now() - Duration::from_secs(9),
            tip: None,
            rested: None,
            held: None,
            near: Instant::now(),
            meter: perf::Meter::default(),
            desks: desks::Switch::start(),
            icons: Icons::default(),
            windows: apps::Windows::default(),
            slots: vec![],
            tray: tray::Tray::default(),
            tray_window: 0,
            status: Status::default(),
            active: 0,
            title: String::new(),
            notice,
            apps: vec![],
            apps_from: list_apps(),
            browser: None,
            listening: None,
            folds: [false; 2],
            media: None,
            playing: media::State::default(),
            seeking: None,
            beating: false,
            ambience: ambience::Ambience::default(),
            plans: vec![],
            theme_edited: None,
            before: None,
            shade: (Slot::Accent, [0.0; 3]),
            explorer_due: Some(Instant::now()),
            explorer_done: String::new(),
            update: update::Update::new(std::env::current_exe().unwrap_or_default()),
            updates: updates::new(),
            guards: vec![],
            problems,
            problems_to,
            ticks: 0,
            script: script.split(';').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect(),
            script_at: Instant::now(),
            old_taskbar: None,
        }
    }

    fn say(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }

    // ---- windows of our own ----

    fn begin(&mut self) {
        self.build_bars();
        // Never takes clicks or the keyboard. 0x20 = the mouse goes through.
        self.tip = Some(Tip::new(create("SanctumTip", "", 0x0800_00A8, Rect::default())));
        let main = self.bars.first().map_or(0, |b| b.hwnd);
        // SAFETY: a timer and a hook that live as long as the program.
        unsafe {
            SetTimer(main, 1, 250, 0);
            SetWinEventHook(3, 3, 0, hook, 0, 0, 0);
            SetWinEventHook(0x8002, 0x8002, 0, hook, 0, 0, 0);
        }
        // Sounds go on after a restart, but never start with Windows.
        self.cfg.ambience_on &= std::env::args().any(|a| a == "--after");
        self.ambience_changed();
        if !self.preview {
            self.bind_keys();
            if self.cfg.replace_taskbar {
                self.take_taskbar();
            }
        }
        self.read_plans();
        self.start_updates();
        self.foreground(unsafe { GetForegroundWindow() });
        self.tick();
    }

    fn main_window(&self) -> H {
        self.bars.first().map_or(0, |b| b.hwnd)
    }

    fn bind_keys(&mut self) {
        if self.preview {
            return;
        }
        let w = self.main_window();
        let mut table = self.cfg.key_table();
        let mut ours = vec![];
        for id in 1..=Bind::ALL.len() as i32 {
            // SAFETY: our own window.
            unsafe { UnregisterHotKey(w, id) };
        }
        for (mods, key, what) in &table {
            if let keys::Do::Tell(n) = what
                // SAFETY: our own window. 0x4000 = no repeats while held.
                && unsafe { RegisterHotKey(w, *n as i32 + 1, mods | 0x4000, *key) } != 0
            {
                ours.push((*mods, *key));
            }
        }
        // Many are taken, as Win+E is by Explorer. Those are listened for.
        table.retain(|t| !ours.contains(&(t.0, t.1)));
        let alone = match self.cfg.win_alone {
            Alone::Start => None,
            Alone::Menu => Some(keys::Do::Tell(0)),
            Alone::Nothing => Some(keys::Do::Nothing),
        };
        keys::set(w, table, alone);
        if let Some(k) = self.cfg.keys.iter().find(|k| keys::parse(&k.1).is_none()) {
            self.say(format!("The shortcut {} is misspelled", k.1));
        }
    }

    fn run_bind(&mut self, n: usize) {
        let Some(b) = Bind::ALL.get(n).map(|b| b.0) else { return };
        let page = match b {
            Bind::Menu => Page::Root,
            Bind::Settings => Page::Settings,
            Bind::Themes => Page::Theme,
            Bind::Power => Page::Power,
            Bind::App(r) => return self.open_role(r),
            Bind::Mixer => return self.open_mixer(),
            Bind::PinBar => return self.toggle(Toggle::AutoHide),
            Bind::Desk(n) => return self.to_desk(n as usize, vec![]),
            Bind::TakeTo(n) => {
                // SAFETY: a plain query.
                let w = main_of(unsafe { GetForegroundWindow() });
                return self.to_desk(n as usize, if is_app_window(w) { vec![w] } else { vec![] });
            }
            Bind::CloseWindow => {
                // SAFETY: asks politely, like clicking the X.
                let w = unsafe { GetForegroundWindow() };
                if is_app_window(w) {
                    unsafe { PostMessageW(w, 0x10, 0, 0) };
                }
                return;
            }
        };
        if self.menu.is_some() { self.close_menu() } else { self.open_menu(page, None) }
    }

    /// Brings a window to the front, from another workspace if it is there.
    fn reach(&mut self, w: H) {
        if !self.desks.elsewhere().iter().any(|e| e.0 == w) || is_app_window(w) {
            activate(w);
        } else if self.preview {
            self.say("On another workspace: not from the preview");
        } else {
            self.desks.show(w);
        }
    }

    /// Goes to a workspace, with these windows.
    fn to_desk(&mut self, n: usize, windows: Vec<H>) {
        self.close_menu();
        if self.status.desks.count == 0 {
            self.say("Workspaces need Windows 11 24H2 or newer");
        } else if self.preview {
            self.say(format!("Workspace {}: not from the preview", n + 1));
        } else if windows.is_empty() {
            self.desks.go(n);
        } else {
            self.desks.take(windows, n);
        }
    }

    // ---- default apps ----

    /// The app for a role when the user chose none.
    fn automatic(&self, r: Role) -> Option<App> {
        let own = |name: &str| kit::program(name).map(|p| App { name: name.into(), open: p.to_string_lossy().into_owned() });
        let found = match r {
            Role::Files => own("Satchel"),
            Role::Terminal => own("Script"),
            Role::Editor => own("Grimoire"),
            Role::Browser => self.browser.clone(),
            _ => None,
        };
        found.or_else(|| r.row().4.iter().find_map(|n| self.apps.iter().find(|a| a.0 == *n)).map(|(name, id)| App { name: name.clone(), open: format!("shell:AppsFolder\\{id}") }))
    }

    fn app_for(&self, r: Role) -> Option<App> {
        self.cfg.default_app(r).cloned().or_else(|| self.automatic(r))
    }

    fn open_role(&mut self, r: Role) {
        let Some(a) = self.app_for(r) else {
            self.say(format!("Choose an app for {} first", r.label()));
            return self.open_menu(Page::Pick(r), None);
        };
        if !win::open_in(&a.open, "", &theme::home()) {
            self.say(format!("Windows couldn't open {}", a.name));
        }
    }

    // ---- changing shortcuts ----

    fn listen(&mut self, k: Option<Key>) {
        if self.listening != k {
            keys::catch(self.main_window(), k.is_some());
            self.listening = k;
        }
    }

    /// The button next to a shortcut: clears it, or brings back the usual keys.
    fn undo_key(&mut self, k: &Key) {
        match k {
            Key::Own(b) => drop(self.cfg.set_key(*b, "")),
            Key::Windows(u) => {
                let changed = self.cfg.windows_keys.iter().any(|w| w.0 == *u);
                self.cfg.set_windows_key(u, if changed { None } else { Some("") });
            }
        }
        self.keys_changed();
    }

    fn keys_changed(&mut self) {
        self.listen(None);
        self.cfg.save();
        self.bind_keys();
        self.refresh_menu();
    }

    fn caught(&mut self, mods: u32, key: u32) {
        let Some(k) = self.listening.clone() else { return };
        match (mods, key) {
            (0, 0x1B) => {
                self.listen(None);
                return self.refresh_menu();
            }
            (0, 0x08 | 0x2E) => {
                let set = match &k {
                    Key::Own(_) => true,
                    Key::Windows(u) => !self.cfg.windows_keys.iter().any(|w| w.0 == *u),
                };
                if set {
                    return self.undo_key(&k);
                }
                self.listen(None);
                return self.refresh_menu();
            }
            _ => {}
        }
        let Some(name) = keys::name(mods, key).filter(|n| keys::parse(n).is_some()) else {
            return self.say("Hold Win, Ctrl or Alt together with another key");
        };
        // Whatever had these keys gives them up.
        let mut lost = None;
        if let Some(w) = self.cfg.windows_keys.iter().find(|w| w.1 == name).map(|w| w.0.clone()) {
            lost = config::windows_key(&w);
            self.cfg.set_windows_key(&w, None);
        }
        match &k {
            Key::Own(b) => lost = self.cfg.set_key(*b, &name).map(|b| b.label()).or(lost).or(config::windows_key(&name)),
            Key::Windows(u) => {
                if let Some(b) = self.cfg.keys.iter().find(|x| x.1 == name).map(|x| x.0) {
                    lost = Some(b.label());
                    self.cfg.set_key(b, "");
                }
                self.cfg.set_windows_key(u, Some(&name));
            }
        }
        if let Some(l) = lost {
            self.say(format!("{name} is no longer used for: {l}"));
        }
        self.keys_changed();
    }

    /// All shortcuts, Sanctum's own first.
    fn key_items(&self, all: bool) -> Vec<Item> {
        let c = &self.cfg;
        let row = |g, title: &str, k: Key, caps: Caps| {
            let caps = if self.listening.as_ref() == Some(&k) { Caps::Listening } else { caps };
            Item::new(g, title, "", Act::Listen(k)).with(More::Keys(caps))
        };
        let mut v = vec![Item::head("Sanctum")];
        v.extend(Bind::ALL.iter().map(|(b, _, name, g)| {
            let keys = c.key(*b);
            row(g, name, Key::Own(*b), if keys.is_empty() { Caps::Unset } else { Caps::Set(keys.into()) })
        }));
        v.push(Item::head("Windows"));
        let (text, _) = self.field(Field::Alone);
        v.push(Item::new("\u{E765}", "Windows key alone", &text, Act::Change(Field::Alone)).with(More::Arrows(Field::Alone)));
        for (n, (title, g)) in [("Apps and tools", "\u{E71D}"), ("Windows and desktops", "\u{E737}")].into_iter().enumerate() {
            let list = config::WINDOWS_KEYS[n];
            let changed = list.iter().filter(|k| c.windows_keys.iter().any(|w| w.0 == k.0)).count();
            let detail = if changed > 0 { format!("{changed} changed") } else { format!("{}", list.len()) };
            v.push(Item::new(g, title, &detail, Act::Fold(n)).with(More::Drop(self.folds[n])));
            if !self.folds[n] && !all {
                continue;
            }
            for (usual, name) in list {
                let owner = c.keys.iter().find(|k| k.1 == *usual).map(|k| k.0.label()).or_else(|| c.windows_keys.iter().find(|w| w.1 == *usual).and_then(|w| config::windows_key(&w.0)));
                let caps = match (c.windows_keys.iter().find(|w| w.0 == *usual), owner) {
                    (Some((_, new)), _) => Caps::Changed(if new.is_empty() { "off".into() } else { new.clone() }),
                    (None, Some(o)) => Caps::Taken(format!("{usual} is: {o}")),
                    (None, None) => Caps::Set((*usual).into()),
                };
                v.push(Item { inside: true, ..row("", name, Key::Windows(usual), caps) });
            }
            if n == 1 {
                // Windows never lets a program have these.
                for (keys, name) in [("Win+L", "Lock"), ("Ctrl+Alt+Delete", "Security screen")] {
                    v.push(Item { inside: true, ..Item::new("\u{E72E}", name, "", Act::None).with(More::Keys(Caps::Fixed(keys.into()))) });
                }
            }
        }
        v
    }

    fn build_bars(&mut self) {
        self.icons.cut = self.cfg.cut_white;
        let mut screens = monitors();
        screens.sort_by_key(|m| (m.area.l, m.area.t) != (0, 0));
        if !self.cfg.all_monitors {
            screens.truncate(1);
        }
        while self.bars.len() > screens.len().max(1) {
            if let Some(b) = self.bars.pop() {
                self.reserve(&b, false);
                // SAFETY: our own window.
                unsafe { DestroyWindow(b.hwnd) };
            }
        }
        self.screens = (monitors(), self.cfg.all_monitors);
        let seen = self.seen();
        for (i, m) in screens.into_iter().enumerate() {
            let r = bar::place(&m, &self.cfg, &self.live.theme);
            if i == self.bars.len() {
                // On top, no taskbar button, never takes the keyboard.
                let w = create("SanctumBar", "Sanctum bar", 0x0800_0088, r);
                self.bars.push(Bar::new(w, m, r, self.cfg.side));
            }
            let mut b = self.bars.remove(i);
            b.monitor = m;
            b.resize(r, self.cfg.side);
            let radius = if self.cfg.floating { (self.live.theme.radius * m.scale) as i32 } else { 0 };
            glass(b.hwnd, self.live.theme.blur, radius, r);
            // A game that just changed the screen would be thrown out of full
            // screen by a bar on top of it.
            b.hidden = covered(&seen, m.area, self.cfg.auto_hide);
            // SAFETY: our own window. 0x10 = don't activate, 0x40 = show, 0x80 = hide.
            unsafe { SetWindowPos(b.hwnd, TOPMOST, r.l, r.t, r.w(), r.h(), if b.hidden { 0x90 } else { 0x50 }) };
            b.folded = false;
            let room = (!self.preview || self.real_room) && !self.cfg.auto_hide;
            self.reserve(&b, room);
            b.reserved = room;
            self.bars.insert(i, b);
        }
        let main = self.bars.first().map_or(0, |b| b.hwnd);
        // SAFETY: our own window. A pinned bar has no use for this timer.
        unsafe { SetTimer(main, 2, if self.cfg.auto_hide { 50 } else { 0x7FFF_FFFF }, 0) };
        // SAFETY: the same.
        unsafe { SetTimer(main, 4, if self.cfg.rest < 100 { 30 } else { 0x7FFF_FFFF }, 0) };
    }

    /// Folds the bar down to a line at the edge of the screen, or back.
    fn fold(&mut self, i: usize, on: bool) {
        let b = &mut self.bars[i];
        if b.folded == on || b.hidden {
            return;
        }
        b.folded = on;
        let t = &self.live.theme;
        let r = if on { bar::edge(&b.monitor, &self.cfg) } else { b.rect };
        if on {
            b.hover = None;
            glass(b.hwnd, Blur::None, 0, r);
            b.blank();
        } else {
            glass(b.hwnd, t.blur, if self.cfg.floating { (t.radius * b.monitor.scale) as i32 } else { 0 }, r);
            if !self.cfg.strip() {
                b.recut();
            }
            self.near = Instant::now();
        }
        b.drawn.clear();
        // SAFETY: our own window. 0x10 = don't activate.
        unsafe { SetWindowPos(b.hwnd, TOPMOST, r.l, r.t, r.w(), r.h(), 0x10) };
        if on { b.blank() } else { self.draw() }
    }

    fn auto_hide(&mut self) {
        if !self.cfg.auto_hide {
            return;
        }
        let p = self.pretend.unwrap_or_else(cursor);
        for i in 0..self.bars.len() {
            // Goes by where the mouse is, not by messages: another window on
            // top of the edge would get those. Not while dragging a window.
            // It has to stay there for a moment, so passing by opens nothing.
            let knocks = self.bars[i].folded && bar::edge(&self.bars[i].monitor, &self.cfg).has(p.x, p.y) && !mouse_held();
            let since = knocks.then(|| self.bars[i].knock.unwrap_or_else(Instant::now));
            self.bars[i].knock = since;
            if since.is_some_and(|s| s.elapsed().as_millis() as i32 >= self.cfg.open_delay) {
                self.bars[i].knock = None;
                self.fold(i, false);
            }
            let (r, e) = (self.bars[i].rect, bar::edge(&self.bars[i].monitor, &self.cfg));
            // The room between a floating bar and the edge counts as well.
            let zone = Rect { l: r.l.min(e.l), r: r.r.max(e.r), t: r.t.min(e.t), b: r.b.max(e.b) };
            if self.menu.is_some() || self.held.is_some() || (!self.bars[i].folded && zone.has(p.x, p.y)) {
                self.near = Instant::now();
            } else if self.near.elapsed() > Duration::from_millis(600) {
                self.fold(i, true);
            }
        }
    }

    /// Keeps maximised windows from covering the bar.
    fn reserve(&self, b: &Bar, on: bool) {
        let m = b.monitor;
        // From the edge of the screen to the inner side of the bar.
        let (edge, rc) = match b.side {
            Side::Left => (0, Rect { r: b.rect.r, ..m.area }),
            Side::Top => (1, Rect { b: b.rect.b, ..m.area }),
            Side::Right => (2, Rect { l: b.rect.l, ..m.area }),
            Side::Bottom => (3, Rect { t: b.rect.t, ..m.area }),
        };
        let mut d = AppBarData { size: size_of::<AppBarData>() as u32, hwnd: b.hwnd, callback: 0x8002, edge, rc, lp: 0 };
        if !on && !b.reserved {
            return;
        }
        // These calls go to the first window named like the taskbar. Ours can't
        // answer them for this same program, so it steps behind Explorer's.
        let step = |to: H| {
            if self.tray_window != 0 {
                // SAFETY: our own window. 0x13 = keep place, size and focus.
                unsafe { SetWindowPos(self.tray_window, to, 0, 0, 0, 0, 0x13) };
            }
        };
        step(1);
        // SAFETY: the struct is live for each call.
        unsafe {
            if !on {
                SHAppBarMessage(1, &mut d);
            } else {
                if !b.reserved {
                    SHAppBarMessage(0, &mut d);
                }
                SHAppBarMessage(3, &mut d);
            }
        }
        step(TOPMOST);
    }

    fn take_taskbar(&mut self) {
        let old = desktop::hide_taskbar();
        self.old_taskbar = Some(old);
        // The guard puts the taskbar back even if this program crashes.
        let started = std::env::current_exe().and_then(|e| hidden(&e.to_string_lossy()).args(["--guard", &std::process::id().to_string(), &old.to_string()]).spawn());
        match started {
            Ok(g) => self.guards.push(g.id()),
            Err(_) => {
                desktop::show_taskbar(old);
                self.old_taskbar = None;
                return self.say("Can't start the safety guard, so the Windows taskbar stays");
            }
        }
        self.tray_window = create("Shell_TrayWnd", "", 0x0800_0088, Rect::default());
        // Asks every program to send its notification icon again.
        // SAFETY: a broadcast without waiting. Explorer sends the same one
        // whenever it restarts.
        unsafe {
            SetWindowPos(self.tray_window, TOPMOST, 0, 0, 0, 0, 0x13);
            SendNotifyMessageW(0xFFFF, TASKBAR_CREATED.with(|t| *t), 0, 0);
        }
    }

    fn give_taskbar(&mut self) {
        if self.tray_window != 0 {
            // SAFETY: our own window.
            unsafe { DestroyWindow(self.tray_window) };
            self.tray_window = 0;
            self.tray.icons.clear();
        }
        if let Some(old) = self.old_taskbar.take() {
            desktop::show_taskbar(old);
        }
    }

    // ---- keeping up to date ----

    /// Tells the icons which app gets which line icon.
    fn name_symbols(&mut self) {
        if !self.live.theme.icon_style.lines() {
            return;
        }
        let shell = |id: &str| Source::File(format!("shell:AppsFolder\\{id}"));
        let mut v: HashMap<Source, Option<&'static str>> = self.apps.iter().map(|(name, id)| (shell(id), symbols::find(name))).collect();
        for s in &self.slots {
            let own = self.cfg.symbols.iter().find(|a| a.0 == s.key).map(|a| symbols::by_name(&a.1));
            let g = match own {
                Some(g) => g,
                // Its name here is that of its window, which could be anything.
                None if s.open.starts_with("shell:") => v.get(&s.icon).copied().flatten(),
                None => symbols::find(&s.name).or_else(|| symbols::find(&apps::file_name(&s.key))),
            };
            v.insert(s.icon.clone(), g);
            v.insert(Source::File(s.open.clone()), g);
            if own.is_some() {
                // The same app in the Start menu's list.
                v.extend(self.apps.iter().filter(|a| a.0.eq_ignore_ascii_case(&s.name)).map(|a| (shell(&a.1), g)));
            }
        }
        let mut colors = HashMap::new();
        if self.live.theme.icon_style == IconStyle::ColorLines {
            // By place in the pins, so moving icons around changes no colours.
            let pins = self.cfg.pins.as_deref().unwrap_or(&[]);
            let mut slots: Vec<&apps::Slot> = self.slots.iter().collect();
            slots.sort_by_key(|s| pins.iter().position(|p| p.key == s.key).unwrap_or(usize::MAX));
            let from = |s: &apps::Slot| if s.open.is_empty() { s.icon.clone() } else { Source::File(s.open.clone()) };
            let own: Vec<_> = slots.iter().map(|s| self.icons.own_color(&from(s))).collect();
            for (s, c) in slots.iter().zip(self.live.theme.app_colors(&own, slots.iter().filter(|s| s.pinned).count())) {
                colors.insert(s.icon.clone(), c);
                colors.insert(from(s), c);
            }
        }
        self.icons.set_symbols(v, colors);
    }

    fn restyle(&mut self) {
        self.name_symbols();
        self.icons.recolor();
        self.build_bars();
        if let Some(m) = &mut self.menu {
            // Forces a new window shape.
            m.rect = Rect::default();
        }
        if let Some(m) = &mut self.mixer {
            m.rect = Rect::default();
        }
        self.with_mixer(|s| s.refresh_menu());
        self.style_windows();
        self.explorer_due = Some(Instant::now() + Duration::from_millis(800));
        self.refresh_menu();
    }

    fn style_windows(&self) {
        if self.preview || !(self.cfg.theme_windows || self.cfg.theme_titles) {
            return;
        }
        for w in windows().into_iter().filter(|w| is_app_window(*w)) {
            self.style_window(w, w == self.active);
        }
    }

    /// Maximised or full screen: then an edge would only be in the way.
    fn whole(&self, w: H) -> bool {
        maximised(w).0 || fills_a_screen(w, false)
    }

    fn style_window(&self, w: H, active: bool) {
        if self.cfg.theme_windows {
            desktop::style_window(w, active, self.whole(w), &self.live.theme);
        }
        if self.cfg.theme_titles {
            desktop::style_title(w, active, &self.live.theme);
        }
    }

    /// See-through windows, for the apps that were given an opacity. Whatever
    /// fills a screen, such as a video, is solid meanwhile. False if Windows
    /// refused one.
    fn fade_windows(&mut self) -> bool {
        if self.cfg.rest >= 100 {
            for f in std::mem::take(&mut self.fading) {
                fade(f.w, f.usual);
            }
        }
        if (self.preview && self.only.is_none()) || (self.cfg.see_through.is_empty() && self.cfg.rest >= 100) {
            return true;
        }
        if self.guards.is_empty() && !self.preview {
            // Puts the windows back if this program crashes.
            match std::env::current_exe().and_then(|e| hidden(&e.to_string_lossy()).args(["--guard", &std::process::id().to_string(), "-"]).spawn()) {
                Ok(g) => self.guards.push(g.id()),
                Err(_) => return false,
            }
        }
        let screens = monitors();
        let mut ok = true;
        let old = std::mem::take(&mut self.fading);
        for s in &self.slots {
            let percent = self.cfg.opacity(&s.key);
            for w in s.windows.iter().filter(|w| self.only.is_none_or(|p| p == pid(**w)) && !s.away.iter().any(|a| a.0 == **w)) {
                let mut r = Rect::default();
                // SAFETY: fills in one Rect.
                unsafe { GetWindowRect(*w, &mut r) };
                let full = screens.iter().any(|m| fills(r, m.area, maximised(*w), self.cfg.auto_hide));
                let was = old.iter().find(|f| f.w == *w);
                if self.cfg.rest < 100 && !full && !self.cfg.never_fade.contains(&s.key) {
                    let f = was.map_or(Fading { w: *w, usual: percent, level: percent as f32, used: Instant::now(), refused: false }, |f| Fading { usual: percent, ..*f });
                    self.fading.push(f);
                    continue;
                }
                ok &= fade(*w, if full { 100 } else { percent });
            }
        }
        // Windows on another workspace stay as they are until they are back.
        self.fading.extend(old.iter().filter(|f| is_app(f.w) && !is_app_window(f.w)));
        ok
    }

    /// One step of fading: windows in use go to their usual opacity, others
    /// to the lower one.
    fn rest(&mut self) {
        if self.fading.is_empty() {
            return;
        }
        let at = window_at(self.pretend.unwrap_or_else(cursor));
        if at != self.over.0 {
            self.over = (at, Instant::now());
        }
        // Passing over a window on the way to another doesn't count.
        let over = if self.over.1.elapsed().as_millis() >= 120 { at } else { 0 };
        // A dialog keeps the window it belongs to in use as well.
        let used = [self.active, main_of(self.active), over, main_of(over)];
        for f in &mut self.fading {
            if used.contains(&f.w) {
                f.used = Instant::now();
            }
            let level = f.next(self.cfg.rest);
            if level != f.level && !f.refused {
                f.refused = !fade_to(f.w, level.round() as u8, true);
            }
            f.level = level;
        }
    }

    fn foreground(&mut self, w: H) {
        if w == 0 || pid(w) == std::process::id() {
            return;
        }
        lens::nudge();
        let old = std::mem::replace(&mut self.active, w);
        if !self.preview {
            for (w, on) in [(old, false), (w, true)] {
                if w != 0 && is_app_window(w) {
                    self.style_window(w, on);
                }
            }
        }
        self.tick();
    }

    fn read_status(&mut self) {
        let mut n = SystemTime::default();
        // SAFETY: fills in one struct.
        unsafe { GetLocalTime(&mut n) };
        let time = if self.cfg.clock_24h { format!("{:02}:{:02}", n.hour, n.minute) } else { format!("{}:{:02} {}", (n.hour + 11) % 12 + 1, n.minute, if n.hour < 12 { "AM" } else { "PM" }) };
        let day = DAYS[n.weekday as usize % 7];
        self.status.clock = if self.cfg.long_date { format!("{day} {} {} {}  {time}", n.day, MONTHS[(n.month as usize + 11) % 12], n.year) } else { format!("{day} {time}") };
        if self.ticks % 4 == 0 {
            self.status.volume = Volume::get().map(|v| v.read());
        }
        self.status.desks = self.desks.state();
        self.meter.want(self.cfg.layout.iter().any(|p| p.perf()));
        self.status.perf = self.meter.read();
        if self.ticks % 20 == 0 {
            self.status.network = network();
            let mut p = PowerStatus::default();
            // SAFETY: fills in one struct.
            let ok = unsafe { GetSystemPowerStatus(&mut p) } != 0;
            self.status.battery = (ok && p.flag & 128 == 0 && p.percent <= 100).then_some((p.percent, p.plugged == 1));
        }
    }

    fn tick(&mut self) {
        self.read_status();
        self.ticks = self.ticks.wrapping_add(1);
        self.follow_theme();
        // Nothing may shift under an icon that is being dragged.
        if self.held.is_none() {
            let mut slots = self.windows.slots(self.cfg.pins.as_deref().unwrap_or(&[]), &self.desks.elsewhere());
            let order = &self.cfg.app_order;
            slots.sort_by_key(|s| order.iter().position(|k| *k == s.key).unwrap_or(usize::MAX));
            if std::mem::replace(&mut self.slots, slots) != self.slots {
                self.name_symbols();
            }
            self.fade_windows();
        }
        self.title = if is_app_window(self.active) { title(self.active) } else { String::new() };
        if let Ok(a) = self.apps_from.try_recv() {
            self.apps = a;
            self.name_symbols();
            self.refresh_menu();
        }
        if let Ok(p) = self.problems.try_recv() {
            self.say(p);
        }
        if self.notice.as_ref().is_some_and(|n| n.1.elapsed().as_secs() > 8) {
            self.notice = None;
        }
        if self.old_taskbar.is_some() {
            desktop::keep_hidden();
            self.tray.prune();
            // Programs send icons to the front-most taskbar window. A game in
            // full screen wants nothing to move above it.
            if !self.playing_full() {
                // SAFETY: our own window.
                unsafe { SetWindowPos(self.tray_window, TOPMOST, 0, 0, 0, 0, 0x13) };
            }
        }
        let whole = self.active != 0 && self.whole(self.active);
        if std::mem::replace(&mut self.active_whole, whole) != whole && !self.preview && is_app_window(self.active) {
            self.style_window(self.active, true);
        }
        if self.ticks % 8 == 0 {
            // Catches windows that opened since the last look.
            self.style_windows();
        }
        self.beat();
        if self.ticks % 4 == 0 {
            self.follow_menus();
        }
        self.make_room_for_fullscreen();
        self.auto_hide();
        self.update_explorer();
        self.poll_updates();
        if self.ticks % 4 == 0 {
            self.look_for_update();
        }
        self.draw();
        self.explain();
        self.run_script();
    }

    // ---- music ----

    /// Keeps the music on the bar, and in its menu, in step with the player.
    fn beat(&mut self) {
        let open = self.menu.as_ref().is_some_and(|m| m.page == Page::Music);
        if !open && !self.cfg.layout.contains(&Piece::Music) {
            self.media = None;
            self.playing = media::State::default();
        } else {
            let old = self.playing.now.take();
            self.playing = self.media.get_or_insert_with(media::Media::start).read();
            let what = |n: &Option<media::Now>| n.as_ref().map(|n| (n.title.clone(), n.artist.clone(), n.playing, n.program.clone(), n.cover.clone(), n.length as i64));
            if open && what(&old) != what(&self.playing.now) && self.menu.as_ref().is_some_and(|m| m.sliding.is_none()) {
                self.refresh_menu();
            }
        }
        let now = self.playing.now.as_ref();
        let playing = now.is_some_and(|n| n.playing);
        let volume = now.and_then(|n| n.program.as_ref()).map(|p| if p.2 { 0 } else { p.1 });
        let music = bar::Music {
            song: now.map_or(String::new(), |n| if n.artist.is_empty() { n.title.clone() } else { format!("{} by {}", n.title, n.artist) }),
            playing,
            // Ears hear loudness by its ratio, so quiet parts still show.
            levels: self.playing.levels.map(|l| if playing { ((l * volume.unwrap_or(100) as f32 / 100.0).sqrt() * bar::LOUD as f32).round() as u8 } else { 0 }),
            percent: volume,
            ambience: self.cfg.ambience_on,
        };
        if playing != self.beating
            && let Some(b) = self.bars.first()
        {
            self.beating = playing;
            // SAFETY: a timer of our own window; slow is as good as off.
            unsafe { SetTimer(b.hwnd, 3, if playing { 130 } else { 0x7FFF_FFFF }, 0) };
        }
        if music != self.status.music {
            self.status.music = music;
            self.draw();
        }
    }

    fn media(&self, d: media::Do) {
        if let Some(m) = &self.media {
            m.act(d);
        }
    }

    fn player_volume(&mut self, percent: Option<u32>, muted: Option<bool>) {
        if let Some((program, p, m)) = self.playing.now.as_mut().and_then(|n| n.program.as_mut()) {
            sound::set_app(program, percent, muted);
            *p = percent.unwrap_or(*p);
            *m = muted.unwrap_or(*m);
        }
        self.media(media::Do::Look);
        self.refresh_menu();
    }

    /// After any change to the background sounds.
    fn ambience_changed(&mut self) {
        self.status.music.ambience = self.cfg.ambience_on;
        // A preview must not make noise.
        if !self.preview {
            self.ambience.set(self.cfg.mix());
        }
    }

    fn music_items(&self) -> Vec<Item> {
        let i = Item::new;
        let Some(n) = &self.playing.now else {
            let mut v = vec![i("\u{EC4F}", "Nothing is playing", "", Act::None)];
            v.push(match self.app_for(Role::Music) {
                Some(a) => Item { icon: Icon::App(Source::File(a.open.clone())), ..i("", &format!("Open {}", a.name), "", Act::Open(a.open, String::new())) },
                None => i("\u{E7B5}", "Choose a music app", "", Act::Go(Page::Pick(Role::Music))),
            });
            return v;
        };
        let app = self.apps.iter().find(|a| a.1.eq_ignore_ascii_case(&n.app)).map(|a| a.0.clone()).or_else(|| n.program.as_ref().map(|p| self.app_name(&p.0))).unwrap_or_else(|| n.app.trim_end_matches(".exe").into());
        let line = |k: u8, text: &str| Item { icon: if k == 0 { Icon::Cover(n.cover.clone()) } else { Icon::Glyph("") }, ..i("", text, "", Act::None).with(More::Song(k)) };
        let mut v = vec![line(0, if n.title.is_empty() { "Untitled" } else { &n.title }), line(1, &n.artist), line(2, &app)];
        v.push(i("", "", "", Act::Media(media::Do::PlayPause)).with(More::Play(n.playing, n.previous, n.next)));
        if n.seek {
            let time = |s: f64| {
                let s = s as u64;
                if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
            };
            let at = self.value(Field::Seek);
            v.push(i("", &time(at as f64 * n.length), &time(n.length), Act::Change(Field::Seek)).with(More::Slider(Field::Seek, at)));
        }
        if let Some((_, percent, muted)) = &n.program {
            v.push(i(if *muted { "\u{E74F}" } else { "\u{E767}" }, "Volume", &if *muted { "off".into() } else { format!("{percent}%") }, Act::MutePlayer).with(More::Slider(Field::Player, *percent as f32 / 100.0)));
        }
        v
    }

    fn ambience_items(&self) -> Vec<Item> {
        let c = &self.cfg;
        let row = |g, name: &str, on: bool, f, percent: u8, act| Item::new(g, name, &if on { format!("{percent}%") } else { "off".into() }, act).with(More::Slider(f, percent as f32 / 100.0));
        let mut v = vec![row(if c.ambience_on { "\u{E769}" } else { "\u{E768}" }, "Ambience", c.ambience_on, Field::Ambience, c.ambience_volume, Act::Ambience)];
        v.extend(ambience::SOUNDS.iter().enumerate().map(|(n, s)| row(s.2, s.1, c.ambience[n].1, Field::Sound(n), c.ambience[n].0, Act::Sound(n))));
        v
    }

    /// Open dropdowns show what is true now.
    fn follow_menus(&mut self) {
        let page = self.menu.as_ref().filter(|m| m.sliding.is_none() && m.scrolling.is_none()).map(|m| m.page.clone());
        match page {
            Some(Page::Music) => self.refresh_menu(),
            Some(p @ (Page::Volume | Page::Network)) if p == Page::Volume || self.ticks % 8 == 0 => {
                self.look_up(&p);
                self.refresh_menu();
            }
            _ => {}
        }
        if self.mixer.as_ref().is_some_and(|m| m.sliding.is_none()) {
            self.look_up(&Page::Mixer);
            self.with_mixer(|s| s.refresh_menu());
        }
    }

    /// Asks Windows for what a page is about to show.
    fn look_up(&mut self, p: &Page) {
        match p {
            Page::Volume => {
                self.outputs = sound::outputs();
                self.mic = Volume::microphone().map(|v| v.read());
                self.status.volume = Volume::get().map(|v| v.read());
            }
            // Its thread already runs when it's on the bar.
            Page::Music => self.playing = self.media.get_or_insert_with(media::Media::start).read(),
            Page::Network => self.net = net::read(),
            Page::Mixer => {
                let mut v = sound::apps();
                v.sort_by_key(|a| (!a.program.is_empty(), self.app_name(&a.program).to_lowercase()));
                self.app_sounds = v;
                self.status.volume = Volume::get().map(|v| v.read());
            }
            _ => {}
        }
    }

    fn app_name(&self, program: &str) -> String {
        if program.is_empty() {
            return "System sounds".into();
        }
        let key = program.to_lowercase();
        if let Some(s) = self.slots.iter().find(|s| s.key == key) {
            return s.name.clone();
        }
        let file = program.rsplit('\\').next().unwrap_or(program);
        let stem = file.rsplit_once('.').map_or(file, |f| f.0);
        let mut c = stem.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    }

    /// Lets the volume window use everything menus can do.
    fn with_mixer(&mut self, f: impl FnOnce(&mut Self)) {
        std::mem::swap(&mut self.menu, &mut self.mixer);
        f(self);
        std::mem::swap(&mut self.menu, &mut self.mixer);
    }

    fn open_mixer(&mut self) {
        self.look_up(&Page::Mixer);
        if let Some(m) = &self.mixer {
            return focus(m.hwnd);
        }
        let Some(m) = monitor_at(cursor()) else { return };
        let w = create("SanctumMenu", "Volume of each app", 0x88, Rect::new(m.area.l, m.area.t, 1, 1));
        let mut m = Menu::new(w, m, Page::Mixer, None);
        m.keep = true;
        self.mixer = Some(m);
        self.with_mixer(|s| s.refresh_menu());
        focus(w);
        if let Some(m) = &mut self.mixer {
            m.repaint();
        }
    }

    /// Follows the shared file, and publishes hand edits of the theme's own file.
    fn follow_theme(&mut self) {
        let file = self.live.store.file(&self.live.theme.name);
        let edited = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if edited != self.theme_edited {
            let first = self.theme_edited.is_none();
            self.theme_edited = edited;
            if !first {
                match self.live.store.load(&self.live.theme.name) {
                    Some(t) => drop(self.live.store.publish(&t)),
                    None => self.say("The theme file has a mistake in it, so the last good version stays"),
                }
            }
        }
        if self.live.poll() {
            self.theme_edited = None;
            self.restyle();
        }
    }

    fn seen(&self) -> Vec<Seen> {
        // What is in front right now: a message about it may still be waiting.
        // SAFETY: a plain query.
        let front = unsafe { GetForegroundWindow() };
        let front = if front == 0 || pid(front) == std::process::id() { self.active } else { front };
        if !self.preview || self.real_room { in_front(front) } else { vec![] }
    }

    /// Whether a program in front has a screen for itself.
    fn playing_full(&self) -> bool {
        self.active != 0 && fills_a_screen(self.active, self.cfg.auto_hide)
    }

    /// Each bar goes by what is in front on its own screen, so a video stays
    /// alone there while the user works on another one.
    fn make_room_for_fullscreen(&mut self) {
        let seen = self.seen();
        for b in &mut self.bars {
            let full = covered(&seen, b.monitor.area, self.cfg.auto_hide);
            if full != b.hidden {
                b.hidden = full;
                show_quietly(b.hwnd, !full);
                b.drawn.clear();
            }
        }
    }

    fn update_explorer(&mut self) {
        if self.preview || self.explorer_due.is_none_or(|d| Instant::now() < d) {
            return;
        }
        self.explorer_due = None;
        let t = self.live.theme.clone();
        // Only colours matter here, so moving the radius doesn't refresh Explorer.
        let key = format!("{} {:?}", self.cfg.theme_explorer, (t.bg, t.fg, t.accent, t.icon_tint, t.icon_strength));
        if key == self.explorer_done {
            return;
        }
        self.explorer_done = key;
        let (on, tx) = (self.cfg.theme_explorer, self.problems_to.clone());
        std::thread::spawn(move || {
            let r = if on { desktop::theme_explorer(&t) } else { desktop::restore_explorer() };
            if let Err(e) = r {
                let _ = tx.send(e);
            }
        });
    }

    fn draw(&mut self) {
        let v = View { cfg: &self.cfg, t: &self.live.theme, slots: &self.slots, tray: &self.tray, status: &self.status, active: self.active, title: &self.title };
        for b in self.bars.iter_mut().filter(|b| !b.hidden && !b.folded) {
            b.draw(&v, &mut self.icons);
        }
    }

    /// Keeps the glass in step with what is behind it.
    fn look_behind(&mut self) {
        for b in lens::fresh() {
            if let Some(bar) = self.bars.iter_mut().find(|x| x.hwnd == b.window && !x.folded && !x.hidden) {
                bar.behind(&b);
            } else if let Some(m) = self.menu.iter_mut().chain(&mut self.mixer).find(|m| m.hwnd == b.window) {
                m.behind(&b);
            } else if let Some(t) = self.tip.as_mut().filter(|t| t.hwnd == b.window) {
                t.behind(&b);
            }
        }
        let mut v = vec![];
        if self.live.theme.blur == Blur::Glass {
            v.extend(self.bars.iter().filter(|b| !b.hidden && !b.folded).map(|b| b.hwnd));
            v.extend(self.menu.iter().chain(&self.mixer).map(|m| m.hwnd));
            v.extend(self.tip.iter().filter(|t| !t.text.is_empty()).map(|t| t.hwnd));
        }
        lens::watch(v);
    }

    /// Shows a message, or what the mouse rests on, in the small label.
    fn explain(&mut self) {
        let Some(tip) = &mut self.tip else { return };
        let now = self.bars.iter().enumerate().find_map(|(i, b)| b.hover.map(|h| (i, h)));
        let rests = now.is_some() && now == self.rested;
        self.rested = now;
        let v = View { cfg: &self.cfg, t: &self.live.theme, slots: &self.slots, tray: &self.tray, status: &self.status, active: self.active, title: &self.title };
        let (text, alert, at) = match (&self.notice, now) {
            (Some(n), _) => (n.0.clone(), true, None),
            (None, Some((i, h))) if rests && self.menu.is_none() && self.held.is_none() => (v.label(h), false, Some((i, h))),
            _ => (String::new(), false, None),
        };
        if text.is_empty() || self.bars.is_empty() {
            return tip.hide();
        }
        if text != tip.text {
            let b = &self.bars[at.map_or(0, |a| a.0)];
            tip.show(&text, alert, at.map_or(b.rect, |a| b.spot(a.1)), &b.monitor, b.side, &self.live.theme);
        }
    }

    // ---- menu ----

    fn open_menu(&mut self, page: Page, anchor: Option<(Rect, Side)>) {
        let page_is_power = page == Page::Power;
        self.close_menu();
        if let Some(t) = &mut self.tip {
            t.hide();
        }
        let p = anchor.map_or_else(|| self.pretend.unwrap_or_else(cursor), |a| Point { x: a.0.l, y: a.0.t });
        let Some(m) = monitor_at(p) else { return };
        let w = create("SanctumMenu", "Sanctum menu", 0x88, Rect::new(m.area.l, m.area.t, 1, 1));
        self.outputs_open = false;
        self.look_up(&page);
        self.browser = win::browser().map(|(name, open)| App { name, open });
        if page == Page::Network {
            // Off to the side: looking for networks takes a few seconds.
            std::thread::spawn(net::scan);
        }
        let calendar = matches!(page, Page::Calendar(_));
        self.menu = Some(Menu::new(w, m, page, anchor));
        if let Some(m) = &mut self.menu {
            m.sizes = self.cfg.menu_sizes;
        }
        if let Some(m) = self.menu.as_mut().filter(|_| calendar) {
            m.sel = 1;
        }
        self.refresh_menu();
        focus(w);
        // Showing a window clears it, so paint again before doing anything else.
        if let Some(m) = &mut self.menu {
            m.repaint();
        }
        if page_is_power {
            self.read_plans();
            self.refresh_menu();
        }
    }

    /// Takes a moment, so only when the list is about to be seen.
    fn read_plans(&mut self) {
        self.plans = hidden("powercfg").arg("/list").output().map(|o| parse_plans(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
    }

    fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() {
            self.menu_closed = Instant::now();
            POINTER.set(ARROW);
            self.listen(None);
            // SAFETY: our own window.
            unsafe { DestroyWindow(m.hwnd) };
        }
    }

    fn refresh_menu(&mut self) {
        let Some(mut m) = self.menu.take() else { return };
        if let Page::Shade(s) = m.page {
            self.shade = (s, self.hsv(s));
            m.hsv = self.shade.1;
        }
        m.items = self.search(&m.page, &m.text);
        m.foot = self.foot(&m.page);
        m.draw(&self.live.theme, &mut self.icons);
        self.menu = Some(m);
    }

    fn search(&self, page: &Page, text: &str) -> Vec<Item> {
        let mut items = self.items(page);
        if text.trim().is_empty() {
            return items;
        }
        match page {
            Page::Shade(_) => {
                return vec![match Rgb::typed(text) {
                    Some(c) => Item { icon: Icon::Color(c), ..Item::new("", &format!("Use {}", c.hex()), "", Act::Shade(c)) },
                    None => Item::new("\u{E790}", "Such as #b48cff, or 180 140 255", "", Act::None),
                }];
            }
            Page::Rename => {
                let n = text.trim();
                let fits = !n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) && !n.ends_with('.');
                return vec![if n == self.live.theme.name {
                    Item::new("\u{E8AC}", "That is its name now", "", Act::None)
                } else if !fits {
                    Item::new("\u{E7BA}", "Windows can't have that in a file name", "", Act::None)
                } else if self.live.store.list().iter().any(|t| t.eq_ignore_ascii_case(n)) {
                    Item::new("\u{E7BA}", "There is a theme with that name", "", Act::None)
                } else {
                    Item::new("\u{E8AC}", &format!("Call it {n}"), "", Act::RenameTheme(n.into()))
                }];
            }
            _ => {}
        }
        let tabs = || menu::TABS.iter().map(|t| t.0.clone()).filter(|p| *p != Page::Arrange);
        let every = |p: Page| if p == Page::Keys { self.key_items(true) } else { self.items(&p) };
        if *page == Page::Root {
            // From the first page, typing searches everything.
            items = self.items(&Page::Root).into_iter().filter(|i| match i.more {
                    More::Card => true,
                    // Our own programs aren't in the Start menu's list.
                    More::Tile => matches!(i.act, Act::Open(..)) && !self.apps.iter().any(|a| a.0.eq_ignore_ascii_case(&i.title)),
                    _ => i.act == Act::Go(Page::Power),
                }).map(|i| i.with(More::None)).collect();
            items.extend([Page::Apps, Page::Power].into_iter().chain(tabs()).flat_map(every));
        } else if page.tab().is_some() && !page.below() && self.menu.as_ref().is_none_or(|m| m.tabbed()) {
            // In the settings it searches all of them.
            let arrange = if *page == Page::Arrange { items } else { vec![] };
            items = arrange.into_iter().chain(tabs().flat_map(every)).collect();
        }
        items.retain(|i| i.act != Act::Back && (!i.passive() || (i.more == More::Note && matches!(page, Page::Symbols(_)))));
        for i in &mut items {
            i.inside = false;
        }
        let used = |i: &Item| if let Act::App(id) = &i.act { self.cfg.used.iter().find(|u| u.0 == *id).map_or(20, |u| 20 + u.1.min(30) as i32 * 5) } else { 0 };
        let mut hits: Vec<(i32, Item)> = items.into_iter().filter_map(|i| if i.more == More::Note { Some((-1000, i)) } else { Some((apps::score(text, &i.title)? + used(&i), i)) }).collect();
        hits.sort_by_key(|h| -h.0);
        hits.into_iter().map(|h| h.1).collect()
    }

    fn foot(&self, page: &Page) -> Vec<Foot> {
        let cog = |page: &str| Foot { icon: "\u{E713}", title: String::new(), act: Act::Open(format!("ms-settings:{page}"), String::new()) };
        match page {
            Page::Volume => vec![Foot { icon: "\u{E9E9}", title: "Volume of each app".into(), act: Act::Mixer }, cog("sound")],
            Page::Network => vec![cog(if self.net.has_wifi && self.net.links.iter().all(|l| l.wifi) { "network-wifi" } else { "network-status" })],
            Page::Calendar(_) => vec![cog("dateandtime")],
            Page::Mixer => vec![cog("apps-volume")],
            Page::Music => {
                let on = self.cfg.ambience_on;
                let mut v = vec![Foot { icon: "\u{E8BE}", title: if on { "Ambience: on" } else { "Ambience" }.into(), act: Act::Go(Page::Ambience) }];
                // The window it plays in, or how loud each app is.
                let program = self.playing.now.as_ref().and_then(|n| n.program.as_ref()).map(|p| apps::stable(&p.0.to_lowercase()));
                let window = program.and_then(|p| self.slots.iter().find(|s| s.key == p)?.windows.last().copied());
                v.push(match window {
                    Some(w) => Foot { icon: "\u{E8A7}", title: String::new(), act: Act::Window(w) },
                    None => Foot { icon: "\u{E9E9}", title: String::new(), act: Act::Mixer },
                });
                v
            }
            Page::Ambience => vec![Foot { icon: "\u{EC4F}", title: "Music".into(), act: Act::Go(Page::Music) }, Foot { icon: "\u{E9E9}", title: String::new(), act: Act::Mixer }],
            _ => vec![],
        }
    }

    fn items(&self, page: &Page) -> Vec<Item> {
        let t = &self.live.theme;
        let i = Item::new;
        let f = |g, title: &str, field| {
            let (value, at) = self.field(field);
            i(g, title, &value, Act::Change(field)).with(at.map_or(More::Arrows(field), |a| More::Slider(field, a)))
        };
        let b = |g, title: &str, on: bool, k| i(g, title, "", Act::Toggle(k)).with(More::Switch(on));
        let go = |g, title: &str, d: &str, p: Page| i(g, title, d, Act::Go(p));
        let app = |(name, id): &(String, String)| Item { title: name.clone(), detail: String::new(), icon: Icon::App(Source::File(format!("shell:AppsFolder\\{id}"))), act: Act::App(id.clone()), more: More::None, inside: false };
        match page {
            Page::Root => {
                let mut v = self.tiles();
                v.extend(
                    [
                        go("\u{E71D}", "All apps", "", Page::Apps),
                        i("\u{E9E9}", "App volume", "", Act::Mixer),
                        Item { icon: Icon::Swatch([t.bg, t.accent, t.accent2, t.accent3, t.fg]), ..go("", "Themes", "", Page::Theme) },
                        go("\u{E713}", "Settings", "", Page::Settings),
                        go("\u{E765}", "Keybinds", "", Page::Keys),
                        go("\u{E7B5}", "Default apps", "", Page::Defaults),
                    ]
                    .map(|i| i.with(More::Card)),
                );
                v.extend(self.update_card());
                let mut n = SystemTime::default();
                // SAFETY: fills in one struct.
                unsafe { GetLocalTime(&mut n) };
                v.push(i("", &format!("{}, {} {}", DAYS[n.weekday as usize % 7], n.day, MONTHS[(n.month as usize + 11) % 12]), "", Act::None).with(More::Note));
                v.extend([i("\u{E72E}", "Lock", "", Act::Power(Power::Lock)), i("\u{E708}", "Sleep", "", Act::Power(Power::Sleep)), go("\u{E7E8}", "Power", "", Page::Power)].map(|i| i.with(More::Button)));
                v
            }
            Page::Apps => self.apps.iter().map(app).collect(),
            Page::Theme => {
                let one = |n: String| {
                    let s = self.live.store.load(&n)?;
                    let used = if n == t.name { "in use" } else { "" };
                    Some(Item { icon: Icon::Swatch([s.bg, s.accent, s.accent2, s.accent3, s.fg]), ..i("", &n, used, Act::Theme(n.clone())) }.with(More::Edit))
                };
                let mut v = vec![
                    i("\u{E70F}", "Edit this theme", &t.name, Act::EditTheme(t.name.clone())).with(More::Next),
                    i("\u{E8C8}", "Copy this theme", "make your own version", Act::CopyTheme),
                    Item::head("Themes"),
                ];
                v.extend(self.live.store.list().into_iter().filter_map(one));
                v
            }
            Page::Edit => {
                let color = |s: Slot| {
                    let c = t.color(s);
                    let auto = if t.automatic(s) == Some(c) { "automatic  " } else { "" };
                    Item { icon: Icon::Color(c), ..go("", s.label(), &format!("{auto}{}", c.hex()), Page::Shade(s)) }.with(More::Next)
                };
                let changed = self.before.as_ref().is_some_and(|b| b.name == t.name && b != t);
                let mut v = vec![
                    go("\u{E8AC}", "Name", &t.name, Page::Rename).with(More::Next),
                    i("\u{E7A7}", "Undo all changes", if changed { "since you opened this page" } else { "nothing changed yet" }, if changed { Act::UndoTheme } else { Act::None }),
                    Item::head("Main colours"),
                ];
                v.extend(Slot::MAIN.map(color));
                v.extend([
                    Item::head("Shape and glass"),
                    f("\u{E71A}", "Corner radius", Field::Radius),
                    f("\u{E91B}", "Border width", Field::Border),
                    f("\u{E799}", "Gaps", Field::Gap),
                    f("\u{E7B3}", "Bar and menu opacity", Field::Opacity),
                    f("\u{E737}", "Window opacity", Field::WindowOpacity),
                    f("\u{E8A7}", "Unfocused window opacity", Field::Unfocused),
                    f("\u{E81E}", "Background blur", Field::Blur),
                    Item::head("Font and icons"),
                    go("\u{E8D2}", "Font", &t.font, Page::Fonts).with(More::Next),
                    f("\u{E8E9}", "Font size", Field::FontSize),
                    f("\u{E790}", "App icons", Field::IconStyle),
                    f("\u{E706}", "Icon colour strength", Field::Icons),
                    color(Slot::IconTint),
                    Item::head("Colours in code and the terminal"),
                ]);
                v.extend((0..16).map(|n| color(Slot::Ansi(n))));
                v.push(Item::head("More"));
                if let Some(o) = Store::original(&t.name) {
                    let same = Slot::MAIN.into_iter().chain((0..16).map(Slot::Ansi)).all(|s| o.color(s) == t.color(s));
                    v.push(i("\u{E777}", "Back to its first colours", if same { "these are they" } else { "as it came with Sanctum" }, if same { Act::None } else { Act::OriginalTheme }));
                }
                v.push(i("\u{E8C8}", "Copy this theme", "make your own version", Act::CopyTheme));
                v.push(i("\u{E8A5}", "Open the theme file", &format!("{}.json", t.name), self.edit(&self.live.store.file(&t.name))));
                v
            }
            Page::Shade(slot) => {
                let c = t.color(*slot);
                let mut v = vec![
                    Item { icon: Icon::Color(c), ..i("", slot.label(), &c.hex(), Act::None) },
                    f("\u{E790}", "Colour", Field::Hue),
                    f("\u{E7A1}", "Strength", Field::Saturation),
                    f("\u{E706}", "Brightness", Field::Brightness),
                ];
                if let Some(o) = self.before.as_ref().filter(|b| b.name == t.name).map(|b| b.color(*slot)).filter(|o| *o != c) {
                    v.push(Item { icon: Icon::Color(o), ..i("", "Put back", &o.hex(), Act::Shade(o)) });
                }
                if matches!(slot, Slot::Accent2 | Slot::Accent3) && c != t.accent {
                    v.push(Item { icon: Icon::Color(t.accent), ..i("", "Same as the primary", "and changes along with it", Act::Shade(t.accent)) });
                }
                if let Some(a) = t.automatic(*slot).filter(|a| *a != c) {
                    let (title, note) = if *slot == Slot::IconTint { ("Same as the primary", "and changes along with it") } else { ("Choose one for me", "goes with the others") };
                    v.push(Item { icon: Icon::Color(a), ..i("", title, note, Act::Shade(a)) });
                }
                // Colours of text need to be read on the background.
                let on = if *slot == Slot::Background { t.fg } else { c };
                if !matches!(slot, Slot::Selection | Slot::IconTint | Slot::Ansi(0 | 8)) && on.contrast(t.bg) < 3.0 {
                    v.push(i("\u{E7BA}", "Hard to see on the background", "", Act::None));
                }
                v.push(Item::head("From this theme"));
                v.extend(t.colors().chunks(11).map(|c| i("", "", "", Act::Shade(c[0])).with(More::Dots(c.to_vec()))));
                v
            }
            Page::Fonts => win::code_fonts().into_iter().map(|n| i("\u{E8D2}", &n, "", Act::Font(n.clone())).with(More::Choice(n == t.font))).collect(),
            Page::Rename => vec![i("\u{E8AC}", &format!("Type a new name for {}", t.name), "", Act::None)],
            Page::Look => {
                let mut v = vec![go("\u{E70F}", "Edit the theme's colours", &t.name, Page::Edit).with(More::Next), f("\u{E790}", "App icons", Field::IconStyle)];
                if !matches!(t.icon_style, IconStyle::Original | IconStyle::Lines) {
                    v.push(f("\u{E706}", "Icon colour strength", Field::Icons));
                }
                if !t.icon_style.lines() {
                    v.push(b("\u{E8C6}", "See-through white in icons", self.cfg.cut_white, Toggle::CutWhite));
                }
                v.extend([
                    f("\u{E71A}", "Corner radius", Field::Radius),
                    f("\u{E91B}", "Border width", Field::Border),
                    f("\u{E799}", "Gaps", Field::Gap),
                    f("\u{E7B3}", "Bar and menu opacity", Field::Opacity),
                    f("\u{E737}", "Window opacity", Field::WindowOpacity),
                    f("\u{E8A7}", "Unfocused window opacity", Field::Unfocused),
                    f("\u{E81E}", "Background blur", Field::Blur),
                    f("\u{E8D2}", "Font size", Field::FontSize),
                    i("\u{E70F}", "Edit the theme file", &format!("{}.json", t.name), self.edit(&self.live.store.file(&t.name))),
                    i("\u{E8C8}", "Copy this theme", "make your own version", Act::CopyTheme),
                ]);
                v
            }
            Page::Bar => {
                let c = &self.cfg;
                let has = |p| c.layout.contains(&p);
                let mut v = vec![
                    Item::head("Place"),
                    b("\u{E718}", "Pinned", !c.auto_hide, Toggle::AutoHide),
                    f("\u{E916}", "Opens after, when hidden", Field::OpenDelay),
                    b("\u{E8A7}", "Floating bar", c.floating, Toggle::Floating),
                    f(c.side.arrow(), "Side of the screen", Field::Position),
                    b("\u{E7F4}", "Bar on every monitor", c.all_monitors, Toggle::AllMonitors),
                    f("\u{E784}", if c.side.upright() { "Bar width" } else { "Bar height" }, Field::BarHeight),
                    f("\u{E8B9}", "Icon size", Field::IconSize),
                    Item::head("Sections"),
                    f("\u{E8E3}", "Line up sections", Field::Justify),
                    f("\u{E799}", "Space between sections", Field::SectionGap),
                    f("\u{E9A6}", "Space at the ends", Field::EndPadding),
                    f("\u{E737}", "Background", Field::Backdrop),
                    Item::head("What is on it"),
                ];
                for p in [Piece::Cpu, Piece::Memory, Piece::Gpu, Piece::Traffic] {
                    v.push(b(p.glyph(), p.label(), has(p), Toggle::Show(p)));
                }
                v.push(b("\u{E8D2}", "Window title", has(Piece::Title), Toggle::Show(Piece::Title)));
                v.push(b("\u{E917}", "24-hour clock", c.clock_24h, Toggle::Clock24));
                v
            }
            Page::Arrange => {
                let l = &self.cfg.layout;
                let mut v: Vec<Item> = l.iter().enumerate().map(|(n, p)| i(p.glyph(), &self.piece_name(*p), "move", Act::Go(Page::Piece(n))).with(More::Arrows(Field::Move(n)))).collect();
                v.extend(Piece::ALL.iter().filter(|p| !l.contains(&p.0) && p.0 != Piece::Edge && !p.0.loose()).map(|p| i("\u{E710}", &format!("Add: {}", p.2), "", Act::Toggle(Toggle::Show(p.0)))));
                v.extend(layout::PRESETS.iter().enumerate().map(|(n, p)| i("\u{E8A9}", &format!("Start over: {}", p.0), "", Act::Preset(n))));
                v
            }
            Page::Piece(n) => {
                let (n, l) = (*n, &self.cfg.layout);
                let Some(p) = l.get(n).copied() else { return vec![] };
                let set = |g, title, page: &str| i(g, title, "", Act::Open(format!("ms-settings:{page}"), String::new()));
                let mut v = match p {
                    Piece::Volume => vec![f("\u{E767}", "Volume", Field::Volume), i("\u{E9E9}", "Volume of each app", "", Act::Mixer), set("\u{E713}", "Sound settings", "sound")],
                    Piece::Music => vec![go("\u{EC4F}", "Music", "", Page::Music), go("\u{E8BE}", "Ambience", "", Page::Ambience)],
                    Piece::Network => vec![set("\u{E713}", "Network settings", "network-status")],
                    Piece::Clock => vec![b("\u{E917}", "24-hour clock", self.cfg.clock_24h, Toggle::Clock24), b("\u{E787}", "Full date on the bar", self.cfg.long_date, Toggle::LongDate), set("\u{E713}", "Date and time settings", "dateandtime")],
                    Piece::Tray => vec![go("\u{E70D}", "Background apps", "", Page::Tray)],
                    p if p.perf() => vec![i("\u{E9D9}", "Open Task Manager", "", Act::Open("taskmgr.exe".into(), String::new()))],
                    _ => vec![],
                };
                v.push(f(p.glyph(), &self.piece_name(p), Field::Move(n)));
                if p != Piece::Edge && !p.loose() {
                    v.push(f("\u{E8E3}", "This section", Field::Side(n)));
                }
                if n > 0 && p != Piece::Edge {
                    if l[n - 1] == Piece::Edge {
                        v.push(i("\u{E7E6}", if self.cfg.side.upright() { "Join with what is above" } else { "Join with what is on the left" }, "", Act::Remove(n - 1)));
                    } else {
                        v.push(i("\u{E784}", "Start a new section here", "", Act::Insert(n, Piece::Edge)));
                    }
                }
                v.push(i("\u{E9E9}", "Add a stretching space after it", "", Act::Insert(n + 1, Piece::Space)));
                v.push(i("\u{E75D}", "Add a small space after it", "", Act::Insert(n + 1, Piece::Gap)));
                if let Piece::Group(_) = p {
                    v.push(i("\u{E711}", "Put these apps back with the others", "", Act::Remove(n)));
                } else if p != Piece::Menu {
                    v.push(i("\u{E711}", "Take off the bar", "", Act::Remove(n)));
                }
                v.push(go("\u{E90E}", "Bar settings", "", Page::Bar));
                v
            }
            Page::Tray => {
                let one = |(n, t): (usize, &tray::TrayIcon)| Item { title: t.name(), detail: String::new(), icon: Icon::App(t.source()), act: Act::Tray(n), more: More::Pin(t.program.clone(), self.cfg.tray_on_bar.contains(&t.program)), inside: false };
                let mut v: Vec<Item> = self.tray.icons.iter().enumerate().filter(|t| t.1.visible()).map(one).collect();
                v.sort_by_key(|i| i.title.to_lowercase());
                if v.is_empty() {
                    v.push(i("\u{E946}", if self.old_taskbar.is_some() { "Nothing is running in the background" } else { "Only while Sanctum replaces the taskbar" }, "", Act::Back));
                }
                v
            }
            Page::Volume => {
                let muted = self.status.volume.is_some_and(|v| v.1);
                let (text, at) = self.field(Field::Volume);
                let mut v = vec![i(if muted { "\u{E74F}" } else { "\u{E767}" }, "Volume", if muted { "off" } else { &text }, Act::Toggle(Toggle::Mute)).with(More::Slider(Field::Volume, at.unwrap_or(0.0)))];
                let now = self.outputs.iter().find(|o| o.main).map_or("Choose an output", |o| &o.name);
                if self.outputs.is_empty() {
                    v.push(i("\u{E7F5}", "No output device", "", Act::None));
                } else {
                    v.push(i("\u{E7F5}", now, "", Act::Outputs).with(More::Drop(self.outputs_open)));
                }
                if self.outputs_open {
                    v.extend(self.outputs.iter().map(|o| i(if o.main { "\u{E73E}" } else { "" }, &o.name, "", Act::Output(o.id.clone())).with(More::Choice(o.main))));
                }
                if let Some((_, off)) = self.mic {
                    let (text, at) = self.field(Field::Mic);
                    v.push(i(if off { "\u{F781}" } else { "\u{E720}" }, "Microphone", if off { "off" } else { &text }, Act::Toggle(Toggle::MuteMic)).with(More::Slider(Field::Mic, at.unwrap_or(0.0))));
                }
                v
            }
            Page::Music => self.music_items(),
            Page::Ambience => self.ambience_items(),
            Page::Mixer => {
                let (text, at) = self.field(Field::Volume);
                let muted = self.status.volume.is_some_and(|v| v.1);
                let mut v = vec![i(if muted { "\u{E74F}" } else { "\u{E767}" }, "Everything", if muted { "off" } else { &text }, Act::Toggle(Toggle::Mute)).with(More::Slider(Field::Volume, at.unwrap_or(0.0)))];
                v.extend(self.app_sounds.iter().enumerate().map(|(n, a)| Item {
                    title: self.app_name(&a.program),
                    detail: if a.muted { "off".into() } else { format!("{}%", a.percent) },
                    icon: if a.program.is_empty() { Icon::Glyph("\u{E7F4}") } else { Icon::App(Source::File(a.program.clone())) },
                    act: Act::MuteApp(n),
                    more: More::Slider(Field::AppVolume(n), a.percent as f32 / 100.0),
                    inside: false,
                }));
                v
            }
            Page::Network => {
                let n = &self.net;
                let mut v = vec![];
                for (k, l) in n.links.iter().enumerate() {
                    let speed = match l.speed {
                        s if s >= 1_000_000_000 => format!("{} Gbps", (s as f64 / 1e8).round() / 10.0),
                        s => format!("{} Mbps", s / 1_000_000),
                    };
                    let state = ["no internet", "no internet", "connected"][self.status.network.min(2) as usize];
                    v.push(i(if l.wifi { "\u{E701}" } else { "\u{E839}" }, &l.name, &format!("{state}, {speed}"), Act::None));
                    v.push(i("\u{E8C8}", "Copy address", &l.address, Act::Copy(l.address.clone())));
                    if k == 0 {
                        v.push(i("\u{E8C8}", "Copy router address", &l.router, Act::Copy(l.router.clone())));
                    }
                }
                if n.links.is_empty() {
                    v.push(i("\u{F384}", "Not connected", "", Act::None));
                }
                for w in &n.wifi {
                    let bars = ["\u{E872}", "\u{E873}", "\u{E874}", "\u{E701}"][(w.signal as usize / 26).min(3)];
                    let (text, act) = match (w.connected, w.profile.is_empty()) {
                        (true, _) => ("leave", Act::LeaveWifi),
                        (_, false) => ("join", Act::JoinWifi(w.profile.clone())),
                        // Windows asks for the password in its own list.
                        _ => (if w.secured { "password" } else { "open" }, Act::Open("ms-availablenetworks:".into(), String::new())),
                    };
                    v.push(i(bars, &w.name, text, act));
                }
                if n.refused {
                    v.push(i("\u{E701}", "Show Wi-Fi networks", "needs location", Act::Open("ms-settings:privacy-location".into(), String::new())));
                } else if n.has_wifi && n.wifi.is_empty() {
                    v.push(i("\u{E701}", "No Wi-Fi networks found", "", Act::None));
                }
                v
            }
            Page::Calendar(by) => {
                let mut n = SystemTime::default();
                // SAFETY: fills in one struct.
                unsafe { GetLocalTime(&mut n) };
                let (ny, nm, nd) = (n.year as i32, n.month as i32, n.day as i32);
                let (y, m) = calendar::shift(ny, nm, *by);
                let first = first_weekday();
                let week = |d: Vec<(String, Day)>| i("", "", "", Act::None).with(More::Week(d));
                let mut v = vec![
                    i("\u{E787}", &format!("{}, {nd} {}", DAYS[n.weekday as usize % 7], MONTHS[nm as usize - 1]), "", Act::None),
                    i("", &format!("{} {y}", MONTHS[m as usize - 1]), if *by == 0 { "" } else { "today" }, Act::Today).with(More::Arrows(Field::Month)),
                    week((0..7).map(|k| (DAYS[(k + first as usize) % 7][..2].to_owned(), Day::Name)).collect()),
                ];
                v.extend(calendar::weeks(y, m, first).iter().map(|w| {
                    week(w.iter().map(|(d, own)| (d.to_string(), if !own { Day::Other } else if (y, m, *d) == (ny, nm, nd) { Day::Today } else { Day::Plain })).collect())
                }));
                v
            }
            Page::Settings => {
                let c = &self.cfg;
                let mut v = vec![
                    Item::head("Windows"),
                    b("\u{E90F}", "Replace the Windows taskbar", c.replace_taskbar, Toggle::ReplaceTaskbar),
                    b("\u{E737}", "Theme window borders", c.theme_windows, Toggle::ThemeWindows),
                    b("\u{E78B}", "Theme title bars", c.theme_titles, Toggle::ThemeTitles),
                    b("\u{E8B7}", "Theme Explorer and Windows colours", c.theme_explorer, Toggle::ThemeExplorer),
                    b("\u{E768}", "Start with Windows", desktop::autostart(), Toggle::Autostart),
                    Item::head("Sound"),
                    f("\u{E767}", "Volume", Field::Volume),
                    i("\u{E9E9}", "Volume of each app", "", Act::Mixer),
                    Item::head("Sanctum"),
                    i("\u{E70F}", "Edit the settings file", "config.json", self.edit(&config::dir().join("config.json"))),
                    i("\u{E72C}", "Restart the shell", "", Act::Restart),
                    i("\u{E711}", "Quit the shell", "brings the Windows taskbar back", Act::Quit),
                ];
                v.extend(self.update_items());
                v
            }
            Page::Keys => self.key_items(false),
            Page::Defaults => {
                let mut v: Vec<Item> = config::Role::ALL
                    .iter()
                    .map(|(r, _, name, g, _)| {
                        let a = self.app_for(*r);
                        let icon = a.as_ref().map_or(Icon::Glyph(g), |a| Icon::App(Source::File(a.open.clone())));
                        Item { icon, ..i(g, name, a.as_ref().map_or("choose an app", |a| &a.name), Act::Go(Page::Pick(*r))).with(More::Next) }
                    })
                    .collect();
                v.push(Item::head("Files and links"));
                v.push(i("\u{E7F8}", "What Windows opens them with", "", Act::Open("ms-settings:defaultapps".into(), String::new())).with(More::Next));
                v
            }
            Page::Pick(r) => {
                let now = self.cfg.default_app(*r);
                let auto = self.automatic(*r);
                let used = |yes: bool| if yes { "in use" } else { "" };
                let mut v = vec![Item {
                    icon: auto.as_ref().map_or(Icon::Glyph("\u{E945}"), |a| Icon::App(Source::File(a.open.clone()))),
                    ..i("", &auto.as_ref().map_or("Automatic".into(), |a| format!("Automatic: {}", a.name)), used(now.is_none()), Act::Choose(*r, None))
                }];
                let one = |(name, id): &(String, String)| {
                    let open = format!("shell:AppsFolder\\{id}");
                    Item { icon: Icon::App(Source::File(open.clone())), ..i("", name, used(now.is_some_and(|a| a.open == open)), Act::Choose(*r, Some((name.clone(), open)))) }
                };
                let likely = |a: &(String, String)| r.row().4.contains(&a.0.as_str()) || now.is_some_and(|n| n.name == a.0);
                v.extend(self.apps.iter().filter(|a| likely(a)).map(one));
                v.push(Item::head("All apps"));
                v.extend(self.apps.iter().filter(|a| !likely(a)).map(one));
                v
            }
            Page::Power => {
                let mut v = vec![
                    i("\u{E72E}", "Lock", "", Act::Power(Power::Lock)),
                    i("\u{E708}", "Sleep", "", Act::Power(Power::Sleep)),
                    go("\u{F3B1}", "Sign out", "", Page::Sure(Power::SignOut)),
                    go("\u{E777}", "Restart", "", Page::Sure(Power::Restart)),
                    go("\u{E7E8}", "Shut down", "", Page::Sure(Power::Shutdown)),
                ];
                v.extend(self.plans.iter().map(|(id, name, on)| i("\u{E945}", &format!("Power plan: {name}"), if *on { "in use" } else { "" }, Act::Plan(id.clone()))));
                v.push(i("\u{E713}", "Screen, sleep and battery settings", "", Act::Open("ms-settings:powersleep".into(), String::new())));
                v
            }
            Page::Sure(p) => {
                let what = match p {
                    Power::Restart => "Yes, restart now",
                    Power::Shutdown => "Yes, shut down now",
                    _ => "Yes, sign out now",
                };
                vec![i("\u{E711}", "No, go back", "", Act::Back), i("\u{E7E8}", what, "", Act::Power(*p))]
            }
            Page::Windows => {
                let mut v = vec![Item::head("Windows that aren't in use"), f("\u{E793}", "Opacity when not focused or under the mouse", Field::Rest), Item::head("Windows' own settings")];
                v.extend([
                ("\u{E7F4}", "Display", "display"),
                ("\u{E767}", "Sound", "sound"),
                ("\u{E774}", "Network and internet", "network-status"),
                ("\u{E702}", "Bluetooth and devices", "bluetooth"),
                ("\u{E771}", "Personalisation", "personalization"),
                ("\u{E91B}", "Desktop background", "personalization-background"),
                ("\u{E71D}", "Installed apps", "appsfeatures"),
                ("\u{E7B5}", "Default apps", "defaultapps"),
                ("\u{E768}", "Startup apps", "startupapps"),
                ("\u{E895}", "Windows Update", "windowsupdate"),
                ("\u{EDA2}", "Storage", "storagesense"),
                ("\u{EA8F}", "Notifications", "notifications"),
                ("\u{E77B}", "Accounts", "yourinfo"),
                ("\u{E72E}", "Privacy and security", "privacy"),
                ("\u{E765}", "Language and keyboard", "regionlanguage"),
                ("\u{E946}", "About this PC", "about"),
            ]
            .iter()
            .map(|(g, name, page)| i(g, name, "", Act::Open(format!("ms-settings:{page}"), String::new()))));
                v
            }
            Page::TakeTo(key) => {
                let Some(s) = self.slots.iter().find(|s| s.key == *key) else { return vec![] };
                let d = self.status.desks;
                (0..d.shown()).map(|n| i("\u{E7C4}", &format!("Workspace {}", n + 1), if n == d.now { "here" } else if d.has_windows(n) { "" } else { "empty" }, Act::TakeTo(s.windows.clone(), n))).collect()
            }
            Page::Symbols(key) => {
                let own = self.cfg.symbols.iter().find(|a| a.0 == *key).map(|a| a.1.as_str());
                let one = |g, title: &str, to: Option<&str>| i(g, title, if own == to { "now" } else { "" }, Act::Symbol(key.clone(), to.map(str::to_owned))).with(More::Button);
                let mut v = vec![one("\u{E72C}", "Automatic", None), one("\u{ECAA}", "The app's own logo", Some("logo"))];
                v.extend(symbols::ALL.iter().map(|s| one(s.1, s.0, Some(s.0))));
                v.push(i("", "", "", Act::None).with(More::Note));
                v
            }
            Page::Slot(key) => {
                let Some(s) = self.slots.iter().find(|s| s.key == *key) else { return vec![] };
                let mut v: Vec<Item> = s.windows.iter().map(|w| Item { title: title(*w), detail: s.away.iter().find(|a| a.0 == *w).map_or(String::new(), |a| format!("workspace {}", a.1 + 1)), icon: Icon::App(s.icon.clone()), act: Act::Window(*w), more: More::None, inside: false }).collect();
                if !s.open.is_empty() {
                    v.push(i("\u{E8A7}", if s.windows.is_empty() { "Open" } else { "New window" }, "", Act::Open(s.open.clone(), String::new())));
                    v.push(if s.pinned { i("\u{E77A}", "Unpin from the bar", "", Act::Pin(key.clone())) } else { i("\u{E718}", "Pin to the bar", "", Act::Pin(key.clone())) });
                }
                let (own, l) = (self.cfg.group(key), &self.cfg.layout);
                if self.slots.iter().filter(|s| self.cfg.group(&s.key) == own).count() > 1 && layout::free_group(l).is_some() {
                    v.push(i("\u{E8A9}", "Give it a section of its own", "", Act::Section(key.clone(), None)));
                }
                for n in l.iter().filter_map(|p| p.apps()).filter(|n| *n != own) {
                    let title = if n == 0 { "Move to the main section".into() } else { format!("Move next to {}", self.piece_name(Piece::Group(n))) };
                    v.push(i("\u{E8AB}", &title, "", Act::Section(key.clone(), Some(n))));
                }
                if let Some(n) = l.iter().position(|p| p.apps() == Some(own)) {
                    v.push(go("\u{E713}", "This section of the bar", "", Page::Piece(n)));
                }
                if t.icon_style.lines() {
                    let now = self.icons.symbol(&s.icon);
                    let name = symbols::ALL.iter().find(|a| Some(a.1) == now).map_or("its logo", |a| a.0);
                    v.push(go(now.unwrap_or("\u{ECAA}"), "Symbol", name, Page::Symbols(key.clone())));
                }
                if s.windows.iter().any(|w| can_fade(*w)) {
                    v.push(f("\u{E793}", "Opacity", Field::AppOpacity));
                }
                if !s.windows.is_empty() && self.cfg.rest < 100 {
                    v.push(b("\u{E890}", "Fade when not in use", !self.cfg.never_fade.contains(key), Toggle::Fades));
                }
                if !s.windows.is_empty() {
                    if self.status.desks.count > 0 {
                        v.push(go("\u{E7C4}", "Move to a workspace", "", Page::TakeTo(key.clone())));
                    }
                    v.push(i("\u{E711}", if s.windows.len() == 1 { "Close window" } else { "Close all windows" }, "", Act::CloseWindows(s.windows.clone())));
                }
                v
            }
        }
    }

    /// The name of a part of the bar. App sections go by what is in them.
    fn piece_name(&self, p: Piece) -> String {
        let Piece::Group(n) = p else { return p.label().into() };
        let names: Vec<String> = self.cfg.app_groups.iter().filter(|g| g.1 == n).map(|g| self.app_name(&g.0)).collect();
        match names.len() {
            0 => p.label().into(),
            1..=2 => names.join(" and "),
            k => format!("{} and {} more", names[0], k - 1),
        }
    }

    /// Apps for the front page: the most used ones, then the default apps,
    /// then what is pinned to the bar.
    fn tiles(&self) -> Vec<Item> {
        let mut top: Vec<_> = self.cfg.used.iter().collect();
        top.sort_by_key(|u| std::cmp::Reverse(u.1));
        let used = top.iter().filter_map(|u| self.apps.iter().find(|a| a.1 == u.0)).take(6).map(|(name, id)| (name.clone(), format!("shell:AppsFolder\\{id}"), Act::App(id.clone())));
        let of = |name: &str, open: &str| (name.to_owned(), open.to_owned(), Act::Open(open.to_owned(), String::new()));
        let roles = config::Role::ALL.iter().filter_map(|r| self.app_for(r.0)).map(|a| of(&a.name, &a.open));
        let pins = self.cfg.pins.iter().flatten().map(|p| of(&p.name, &p.open));
        let mut v: Vec<Item> = vec![];
        for (name, open, act) in used.chain(roles).chain(pins) {
            if !v.iter().any(|i| i.title.eq_ignore_ascii_case(&name)) {
                v.push(Item { title: name, icon: Icon::App(Source::File(open)), ..Item::new("", "", "", act).with(More::Tile) });
            }
        }
        v
    }

    /// Opens one of our own files in the default editor.
    fn edit(&self, file: &std::path::Path) -> Act {
        let a = self.app_for(Role::Editor).map_or("notepad.exe".into(), |a| a.open);
        Act::Open(a, format!("\"{}\"", file.display()))
    }

    /// Puts an app in a section, in front of the nth icon there.
    fn set_section(&mut self, key: &str, group: u8, before: Option<usize>) {
        let mut names: Vec<String> = self.slots.iter().map(|s| s.key.clone()).filter(|k| k != key).collect();
        let there: Vec<String> = self.slots.iter().map(|s| s.key.clone()).filter(|k| self.cfg.group(k) == group).collect();
        // Before the first one from there on that isn't the app itself.
        let next = there.iter().skip(before.unwrap_or(usize::MAX)).find(|k| *k != key);
        let last = there.iter().rfind(|k| *k != key);
        let place = |k: &String| names.iter().position(|n| n == k);
        let at = next.and_then(place).or_else(|| last.and_then(place).map(|i| i + 1)).unwrap_or(names.len());
        names.insert(at, key.to_owned());
        // Apps that are closed keep their place after the others.
        names.extend(self.cfg.app_order.iter().filter(|k| !self.slots.iter().any(|s| s.key == **k)).cloned());
        self.cfg.app_order = names;
        self.cfg.app_groups.retain(|g| g.0 != key);
        if group > 0 {
            self.cfg.app_groups.push((key.to_owned(), group));
        }
        self.set_layout(self.cfg.layout.clone());
    }

    /// The colour whose page is open.
    fn slot(&self) -> Option<Slot> {
        match self.menu.as_ref().map(|m| &m.page) {
            Some(Page::Shade(s)) => Some(*s),
            _ => None,
        }
    }
    fn hsv(&self, s: Slot) -> [f32; 3] {
        let c = self.live.theme.color(s);
        // Where the sliders are, unless the colour was changed some other way.
        if self.shade.0 == s && Rgb::from_hsv(self.shade.1) == c { self.shade.1 } else { c.hsv() }
    }
    fn paint(&mut self, s: Slot, c: Rgb, hsv: [f32; 3]) {
        let mut t = self.live.theme.clone();
        t.set_color(s, c);
        self.shade = (s, hsv);
        self.recolor(t);
    }

    /// Smallest, largest and step of a setting that is a number.
    fn range(f: Field) -> Option<(f32, f32, f32)> {
        Some(match f {
            Field::Radius => (0.0, 32.0, 2.0),
            Field::Border => (0.0, 8.0, 1.0),
            Field::Gap => (0.0, 40.0, 2.0),
            Field::Opacity | Field::WindowOpacity | Field::Unfocused => (0.0, 1.0, 0.05),
            Field::Icons => (0.0, 1.0, 0.1),
            Field::FontSize => (8.0, 32.0, 1.0),
            Field::Hue => (0.0, 359.0, 1.0),
            Field::Saturation | Field::Brightness => (0.0, 1.0, 0.01),
            Field::BarHeight => (24.0, 80.0, 2.0),
            Field::IconSize => (12.0, 64.0, 2.0),
            Field::SectionGap => (0.0, 60.0, 2.0),
            Field::EndPadding => (0.0, 200.0, 2.0),
            Field::OpenDelay => (0.0, 1000.0, 50.0),
            Field::Volume | Field::Mic | Field::AppVolume(_) => (0.0, 100.0, 1.0),
            Field::Player | Field::Ambience | Field::Sound(_) => (0.0, 100.0, 1.0),
            Field::Seek => (0.0, 1.0, 0.0005),
            // Lower, and a window could get lost.
            Field::AppOpacity | Field::Rest => (30.0, 100.0, 5.0),
            Field::Blur | Field::IconStyle | Field::Month | Field::Move(_) | Field::Side(_) | Field::Backdrop | Field::Justify | Field::Position | Field::Alone => return None,
        })
    }

    fn value(&self, f: Field) -> f32 {
        let (t, c) = (&self.live.theme, &self.cfg);
        match f {
            Field::Radius => t.radius,
            Field::Border => t.border,
            Field::Gap => t.gap,
            Field::Opacity => t.opacity,
            Field::WindowOpacity => t.window(),
            Field::Unfocused => t.unfocused(),
            Field::Icons => t.icon_strength,
            Field::FontSize => t.font_size,
            Field::Hue | Field::Saturation | Field::Brightness => {
                let hsv = self.hsv(self.shade.0);
                hsv[match f { Field::Hue => 0, Field::Saturation => 1, _ => 2 }]
            }
            Field::BarHeight => c.bar_height as f32,
            Field::IconSize => c.icon_size as f32,
            Field::SectionGap => c.section_gap as f32,
            Field::EndPadding => c.end_padding as f32,
            Field::OpenDelay => c.open_delay as f32,
            Field::Volume => self.status.volume.map_or(0.0, |v| v.0 as f32),
            Field::Mic => self.mic.map_or(0.0, |v| v.0 as f32),
            Field::AppVolume(n) => self.app_sounds.get(n).map_or(0.0, |a| a.percent as f32),
            Field::Player => self.playing.now.as_ref().and_then(|n| n.program.as_ref()).map_or(0.0, |p| p.1 as f32),
            Field::Seek => self.seeking.unwrap_or_else(|| self.playing.now.as_ref().filter(|n| n.length > 0.0).map_or(0.0, |n| (n.position() / n.length) as f32)),
            Field::Ambience => c.ambience_volume as f32,
            Field::Sound(n) => c.ambience[n].0 as f32,
            Field::Rest => c.rest as f32,
            Field::AppOpacity => self.menu_app().map_or(100.0, |k| c.opacity(k) as f32),
            _ => 0.0,
        }
    }

    fn seek(&mut self, to: f32) {
        let at = self.playing.now.as_mut().map(|n| {
            let at = to as f64 * n.length;
            n.jump(at);
            at
        });
        if let Some(at) = at {
            self.media(media::Do::Seek(at));
        }
    }

    /// The app whose menu is open.
    fn menu_app(&self) -> Option<&str> {
        match self.menu.as_ref().map(|m| &m.page) {
            Some(Page::Slot(k)) => Some(k),
            _ => None,
        }
    }

    /// A setting as text, and how far along its slider it is.
    fn field(&self, f: Field) -> (String, Option<f32>) {
        let v = self.value(f);
        let text = match f {
            Field::Opacity | Field::WindowOpacity | Field::Unfocused | Field::Icons | Field::Saturation | Field::Brightness => format!("{:.0}%", v * 100.0),
            Field::Hue => format!("{v:.0}\u{b0}"),
            Field::Volume if self.status.volume.is_none() => "none".into(),
            Field::Volume | Field::Mic | Field::AppVolume(_) | Field::AppOpacity => format!("{v:.0}%"),
            Field::Rest if v >= 100.0 => "off".into(),
            Field::Rest => format!("{v:.0}%"),
            Field::OpenDelay if v == 0.0 => "at once".into(),
            Field::OpenDelay => format!("{} s", v / 1000.0),
            Field::Blur => self.live.theme.blur.name().into(),
            Field::IconStyle => match self.live.theme.icon_style {
                IconStyle::Palette => "theme colours",
                IconStyle::Accent => "accent",
                IconStyle::Own => "icon's own colour",
                IconStyle::Original => "original",
                IconStyle::Lines => "lines",
                IconStyle::ColorLines => "lines, colours",
                IconStyle::OwnLines => "lines, own colour",
            }
            .into(),
            Field::Move(_) => "move".into(),
            Field::Side(n) => match self.cfg.justify {
                Justify::Spaces => self.end(["left", "middle", "right"][layout::side(&self.cfg.layout, n)]).into(),
                j => self.end(config::label(j, &Justify::ALL)).into(),
            },
            Field::Backdrop => config::label(self.cfg.back, &Backdrop::ALL).into(),
            Field::Justify => self.end(config::label(self.cfg.justify, &Justify::ALL)).into(),
            Field::Position => config::label(self.cfg.side, &Side::ALL).into(),
            Field::Alone => config::label(self.cfg.win_alone, &Alone::ALL).into(),
            _ => format!("{v}"),
        };
        (text, Self::range(f).map(|(lo, hi, _)| ((v - lo) / (hi - lo)).clamp(0.0, 1.0)))
    }

    fn set_value(&mut self, f: Field, v: f32) {
        let Some((lo, hi, step)) = Self::range(f) else { return };
        let v = ((v / step).round() * step).clamp(lo, hi);
        if (v - self.value(f)).abs() < step * 0.4 {
            return;
        }
        let mut t = self.live.theme.clone();
        match f {
            Field::Volume => {
                if let Some(x) = Volume::get() {
                    x.set(v as u32);
                    self.status.volume = Some(x.read());
                }
                self.refresh_menu();
                return self.draw();
            }
            Field::Mic => {
                if let Some(x) = Volume::microphone() {
                    x.set(v as u32);
                    self.mic = Some(x.read());
                }
                return self.refresh_menu();
            }
            Field::AppVolume(n) => {
                if let Some(a) = self.app_sounds.get_mut(n) {
                    a.percent = v as u32;
                    sound::set_app(&a.program, Some(a.percent), None);
                }
                return self.refresh_menu();
            }
            Field::Player => return self.player_volume(Some(v as u32), (v > 0.0).then_some(false)),
            Field::Seek => {
                // Dragging only shows the time; the player jumps on release.
                if self.menu.as_ref().is_some_and(|m| m.sliding.is_some()) {
                    self.seeking = Some(v);
                } else {
                    self.seek(v);
                }
                return self.refresh_menu();
            }
            Field::Ambience | Field::Sound(_) => {
                match f {
                    Field::Sound(n) => self.cfg.ambience[n] = (v as u8, true),
                    _ => self.cfg.ambience_volume = v as u8,
                }
                self.cfg.save();
                self.ambience_changed();
                return self.refresh_menu();
            }
            Field::AppOpacity => {
                let Some(key) = self.menu_app().map(str::to_owned) else { return };
                // Before the setting goes, or nothing would make it solid.
                if v >= 100.0 && !self.preview {
                    for w in self.slots.iter().filter(|s| s.key == key).flat_map(|s| &s.windows) {
                        fade(*w, 100);
                    }
                }
                self.cfg.set_opacity(&key, v as u8);
                self.cfg.save();
                if !self.fade_windows() {
                    self.say("Windows doesn't let Sanctum change every window: some run as administrator or set their own opacity");
                }
                return self.refresh_menu();
            }
            Field::OpenDelay => {
                self.cfg.open_delay = v as i32;
                self.cfg.save();
                return self.refresh_menu();
            }
            Field::Rest => {
                self.cfg.rest = v as u8;
                self.cfg.save();
                let main = self.bars.first().map_or(0, |b| b.hwnd);
                // SAFETY: our own window.
                unsafe { SetTimer(main, 4, if v < 100.0 { 30 } else { 0x7FFF_FFFF }, 0) };
                self.fade_windows();
                return self.refresh_menu();
            }
            Field::Hue | Field::Saturation | Field::Brightness => {
                let Some(s) = self.slot() else { return };
                let mut hsv = self.hsv(s);
                hsv[match f { Field::Hue => 0, Field::Saturation => 1, _ => 2 }] = v;
                return self.paint(s, Rgb::from_hsv(hsv), hsv);
            }
            Field::BarHeight => self.cfg.bar_height = v as i32,
            Field::IconSize => self.cfg.icon_size = v as i32,
            Field::SectionGap => self.cfg.section_gap = v as i32,
            Field::EndPadding => self.cfg.end_padding = v as i32,
            Field::Radius => t.radius = v,
            Field::Border => t.border = v,
            Field::Gap => t.gap = v,
            Field::Opacity => {
                // Each slider moves only its own.
                t.window_opacity.get_or_insert(t.opacity);
                t.opacity = v;
            }
            Field::WindowOpacity => t.window_opacity = Some(v),
            Field::Unfocused => t.unfocused_opacity = Some(v),
            Field::Icons => t.icon_strength = v,
            Field::FontSize => t.font_size = v,
            _ => {}
        }
        if t == self.live.theme {
            self.cfg.save();
            self.restyle();
        } else {
            self.save_theme(t);
        }
    }

    fn change(&mut self, f: Field, by: isize) {
        let mut t = self.live.theme.clone();
        match f {
            Field::Blur => {
                let at = Blur::ALL.iter().position(|b| b.0 == t.blur).unwrap_or(0) as isize;
                t.blur = Blur::ALL[(at + by).rem_euclid(Blur::ALL.len() as isize) as usize].0;
                self.save_theme(t);
            }
            Field::IconStyle => {
                let at = IconStyle::ALL.iter().position(|b| b.0 == t.icon_style).unwrap_or(0) as isize;
                t.icon_style = IconStyle::ALL[(at + by).rem_euclid(IconStyle::ALL.len() as isize) as usize].0;
                self.save_theme(t);
            }
            Field::Month => {
                if let Some(Page::Calendar(n)) = self.menu.as_mut().map(|m| &mut m.page) {
                    *n = (*n + by as i32).clamp(-2400, 2400);
                }
                self.refresh_menu();
            }
            Field::Backdrop | Field::Justify | Field::Position => {
                match f {
                    Field::Position => self.cfg.side = config::next(self.cfg.side, &Side::ALL, by),
                    Field::Backdrop => self.cfg.back = config::next(self.cfg.back, &Backdrop::ALL, by),
                    _ => self.cfg.justify = config::next(self.cfg.justify, &Justify::ALL, by),
                }
                self.cfg.save();
                self.restyle();
            }
            Field::Alone => {
                self.cfg.win_alone = config::next(self.cfg.win_alone, &Alone::ALL, by);
                self.keys_changed();
            }
            Field::Side(i) => {
                let Some(p) = self.cfg.layout.get(i).copied() else { return };
                self.own_places();
                let to = (layout::side(&self.cfg.layout, i) as isize + by).rem_euclid(3) as usize;
                self.set_layout(layout::move_to(&self.cfg.layout, i, to));
                let now = self.cfg.layout.iter().position(|x| *x == p).unwrap_or(0);
                if let Some(Page::Piece(n)) = self.menu.as_mut().map(|m| &mut m.page) {
                    *n = now;
                }
                self.refresh_menu();
            }
            Field::Move(i) => {
                let Some(to) = i.checked_add_signed(by).filter(|t| *t < self.cfg.layout.len() && i < self.cfg.layout.len()) else { return };
                let p = self.cfg.layout[i];
                let mut l = self.cfg.layout.clone();
                l.swap(i, to);
                let next = to.checked_add_signed(by).filter(|n| *n < l.len());
                if let (true, Some(n)) = (layout::tidy(&l) == self.cfg.layout, next) {
                    // Tidying undid the step, as for a space at an edge: go past it.
                    l.swap(to, n);
                }
                self.set_layout(layout::tidy(&l));
                // The selection stays on what was moved.
                let l = &self.cfg.layout;
                let now = if l.get(to) == Some(&p) { to } else { (0..l.len()).filter(|n| l[*n] == p).min_by_key(|n| n.abs_diff(to)).unwrap_or(0) };
                if let Some(m) = &mut self.menu {
                    match &mut m.page {
                        Page::Piece(n) => *n = now,
                        _ => m.sel = now,
                    }
                }
                self.refresh_menu();
            }
            f => {
                if let Some((_, _, step)) = Self::range(f) {
                    let step = if matches!(f, Field::Volume | Field::Mic | Field::AppVolume(_) | Field::Player | Field::Ambience | Field::Sound(_) | Field::Hue) {
                        5.0
                    } else if matches!(f, Field::Saturation | Field::Brightness) {
                        0.05
                    } else if f == Field::Seek {
                        // Five seconds.
                        self.playing.now.as_ref().map_or(step, |n| (5.0 / n.length.max(5.0)) as f32)
                    } else {
                        step
                    };
                    self.set_value(f, self.value(f) + step * by as f32);
                }
            }
        }
    }

    /// The word for an end of the bar: an upright one has a top and a bottom.
    fn end(&self, word: &'static str) -> &'static str {
        match word {
            "left" if self.cfg.side.upright() => "top",
            "right" if self.cfg.side.upright() => "bottom",
            w => w,
        }
    }

    /// Sections that were lined up as a whole get spaces that keep them there,
    /// so that one of them can be moved.
    fn own_places(&mut self) {
        let l = &self.cfg.layout;
        let boxed: Vec<usize> = layout::runs(l).into_iter().filter(|r| !layout::only_space(&l[r.clone()])).map(|r| r.start).collect();
        let pieces: Vec<Piece> = boxed.iter().map(|i| l[*i]).collect();
        let last = pieces.len().saturating_sub(1);
        let side = |n: usize| match self.cfg.justify {
            Justify::Left | Justify::Spaces => 0,
            Justify::Middle => 1,
            Justify::Right => 2,
            Justify::Spread => (n > 0) as usize + (n > 0 && n == last) as usize,
        };
        if self.cfg.justify == Justify::Spaces {
            return;
        }
        let mut new = l.clone();
        for (n, p) in pieces.iter().enumerate() {
            if let Some(at) = new.iter().position(|x| x == p) {
                new = layout::move_to(&new, at, side(n));
            }
        }
        (self.cfg.layout, self.cfg.justify) = (new, Justify::Spaces);
    }

    fn set_layout(&mut self, l: Vec<Piece>) {
        self.cfg.layout = l;
        self.cfg.tidy_groups();
        if let Some(m) = &mut self.menu {
            m.forget_ahead();
        }
        self.cfg.save();
        self.read_status();
        for b in &mut self.bars {
            b.hover = None;
        }
        self.draw();
    }

    fn save_theme(&mut self, t: Theme) {
        if let Err(e) = self.live.store.save(&t) {
            return self.say(format!("Can't save the theme: {e}"));
        }
        self.live.theme = t;
        self.theme_edited = None;
        self.restyle();
    }

    /// The same when only colours changed, as while a slider is dragged:
    /// everything keeps its place and is only drawn again.
    fn recolor(&mut self, t: Theme) {
        if let Err(e) = self.live.store.save(&t) {
            return self.say(format!("Can't save the theme: {e}"));
        }
        self.live.theme = t;
        self.theme_edited = None;
        self.name_symbols();
        self.icons.recolor();
        self.draw();
        self.with_mixer(|s| s.refresh_menu());
        self.style_windows();
        self.explorer_due = Some(Instant::now() + Duration::from_millis(800));
        self.refresh_menu();
    }

    fn mute(&mut self) {
        if let Some(v) = Volume::get() {
            v.mute(!v.read().1);
            self.status.volume = Some(v.read());
        }
    }

    fn volume(&mut self, by: i32) {
        if let Some(v) = Volume::get() {
            v.set((v.read().0 as i32 + by).clamp(0, 100) as u32);
            self.status.volume = Some(v.read());
        }
        self.refresh_menu();
        self.draw();
    }

    fn toggle(&mut self, k: Toggle) {
        let app = self.menu_app().map(str::to_owned);
        let c = &mut self.cfg;
        match k {
            Toggle::Fades => {
                let Some(app) = app else { return };
                if c.never_fade.contains(&app) { c.never_fade.retain(|a| *a != app) } else { c.never_fade.push(app) }
                c.save();
                self.fade_windows();
                return self.refresh_menu();
            }
            Toggle::AutoHide => c.auto_hide = !c.auto_hide,
            Toggle::LongDate => c.long_date = !c.long_date,
            Toggle::Mute => {
                self.mute();
                self.draw();
                return self.refresh_menu();
            }
            Toggle::MuteMic => {
                if let Some(v) = Volume::microphone() {
                    v.mute(!v.read().1);
                    self.mic = Some(v.read());
                }
                return self.refresh_menu();
            }
            Toggle::Show(p) => {
                let l = match c.layout.iter().position(|x| *x == p) {
                    Some(i) => {
                        c.layout.remove(i);
                        layout::tidy(&c.layout)
                    }
                    None => layout::show(&c.layout, p),
                };
                self.set_layout(l);
                return self.refresh_menu();
            }
            Toggle::Floating => c.floating = !c.floating,
            Toggle::AllMonitors => c.all_monitors = !c.all_monitors,
            Toggle::CutWhite => c.cut_white = !c.cut_white,
            Toggle::Clock24 => c.clock_24h = !c.clock_24h,
            Toggle::ReplaceTaskbar => {
                c.replace_taskbar = !c.replace_taskbar;
                if !self.preview {
                    if self.cfg.replace_taskbar { self.take_taskbar() } else { self.give_taskbar() }
                }
            }
            Toggle::ThemeWindows => {
                c.theme_windows = !c.theme_windows;
                if !c.theme_windows && !self.preview {
                    desktop::plain_windows();
                }
            }
            Toggle::ThemeTitles => {
                c.theme_titles = !c.theme_titles;
                if !c.theme_titles && !self.preview {
                    desktop::plain_titles();
                }
            }
            Toggle::LookDaily => c.look_for_updates = !c.look_for_updates,
            Toggle::ThemeExplorer => c.theme_explorer = !c.theme_explorer,
            Toggle::Autostart => {
                if !self.preview {
                    desktop::set_autostart(!desktop::autostart());
                }
            }
        }
        self.cfg.save();
        self.read_status();
        self.restyle();
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Go(p) => {
                if p == Page::Power {
                    self.read_plans();
                }
                if p == Page::Edit && self.before.as_ref().is_none_or(|b| b.name != self.live.theme.name) {
                    self.before = Some(self.live.theme.clone());
                }
                let name = if p == Page::Rename { self.live.theme.name.clone() } else { String::new() };
                if let Some(m) = &mut self.menu {
                    m.go(p);
                    m.text = name;
                }
            }
            Act::Back => {
                if let Some(m) = &mut self.menu {
                    m.go_back();
                }
            }
            Act::None => {}
            Act::Listen(k) => self.listen(if self.listening.as_ref() == Some(&k) { None } else { Some(k) }),
            Act::Fold(n) => self.folds[n] = !self.folds[n],
            Act::Choose(r, app) => {
                self.cfg.default_apps.retain(|a| a.0 != r);
                if let Some((name, open)) = app {
                    self.cfg.default_apps.push((r, App { name, open }));
                    self.cfg.default_apps.sort_by_key(|a| Role::ALL.iter().position(|r| r.0 == a.0));
                }
                self.cfg.save();
                if let Some(m) = &mut self.menu {
                    m.text.clear();
                    m.go_back();
                }
            }
            Act::Today => {
                if let Some(m) = &mut self.menu {
                    m.page = Page::Calendar(0);
                }
            }
            Act::Outputs => self.outputs_open = !self.outputs_open,
            Act::Output(id) => {
                self.outputs_open = false;
                if let Some(m) = &mut self.menu {
                    // Back on the row that shows the choice.
                    m.sel = m.items.iter().position(|i| matches!(i.more, More::Drop(_))).unwrap_or(0);
                }
                if !sound::use_output(&id) {
                    self.say("Windows didn't switch the sound device");
                }
                self.look_up(&Page::Volume);
            }
            Act::Media(d) => self.media(d),
            Act::MutePlayer => {
                let off = self.playing.now.as_ref().and_then(|n| n.program.as_ref()).is_some_and(|p| p.2);
                self.player_volume(None, Some(!off));
            }
            Act::Ambience => {
                self.cfg.ambience_on = !self.cfg.ambience_on;
                // On with nothing chosen would be silent.
                if self.cfg.ambience_on && self.cfg.ambience.iter().all(|a| !a.1) {
                    self.cfg.ambience[0].1 = true;
                }
                self.cfg.save();
                self.ambience_changed();
            }
            Act::Sound(n) => {
                // With everything off, a click means: play this.
                let on = !self.cfg.ambience[n].1 || !self.cfg.ambience_on;
                self.cfg.ambience[n].1 = on;
                self.cfg.ambience_on = self.cfg.ambience.iter().any(|a| a.1);
                self.cfg.save();
                self.ambience_changed();
            }
            Act::MuteApp(n) => {
                if let Some(a) = self.app_sounds.get_mut(n) {
                    a.muted = !a.muted;
                    sound::set_app(&a.program, None, Some(a.muted));
                }
            }
            Act::JoinWifi(_) | Act::LeaveWifi => {
                let ok = if let Act::JoinWifi(p) = &a { net::join(p) } else { net::leave() };
                if !ok {
                    self.say("Windows didn't change the Wi-Fi connection");
                }
                self.look_up(&Page::Network);
            }
            Act::Change(f) => return self.change(f, 1),
            Act::Toggle(k) => return self.toggle(k),
            Act::Theme(n) => {
                if let Err(e) = self.live.store.set(&n) {
                    self.say(e.to_string());
                }
                self.live = Live::start(self.live.store.clone());
                self.theme_edited = None;
                return self.restyle();
            }
            Act::EditTheme(n) => {
                if n != self.live.theme.name {
                    self.act(Act::Theme(n.clone()));
                }
                // A theme with a mistake in it wasn't loaded.
                if n != self.live.theme.name {
                    return;
                }
                self.before = Some(self.live.theme.clone());
                if let Some(m) = &mut self.menu {
                    m.go(Page::Edit);
                }
            }
            Act::Shade(c) => {
                let Some(s) = self.slot() else { return };
                if let Some(m) = &mut self.menu {
                    m.text.clear();
                }
                return self.paint(s, c, c.hsv());
            }
            Act::UndoTheme => {
                if let Some(b) = self.before.clone().filter(|b| b.name == self.live.theme.name) {
                    return self.save_theme(b);
                }
            }
            Act::OriginalTheme => {
                if let Some(o) = Store::original(&self.live.theme.name) {
                    let mut t = self.live.theme.clone();
                    for s in Slot::MAIN.into_iter().chain((0..16).map(Slot::Ansi)) {
                        t.set_color(s, o.color(s));
                    }
                    // Last, or it would still follow what the others were.
                    t.set_color(Slot::Accent2, o.accent2);
                    t.set_color(Slot::Accent3, o.accent3);
                    return self.recolor(t);
                }
            }
            Act::RenameTheme(n) => match self.live.store.rename(&self.live.theme, &n) {
                Ok(t) => {
                    if let Some(b) = self.before.as_mut().filter(|b| b.name == self.live.theme.name) {
                        b.name = t.name.clone();
                    }
                    self.live.theme = t;
                    self.theme_edited = None;
                    if let Some(m) = &mut self.menu {
                        m.leave();
                        m.forget_ahead();
                    }
                }
                Err(e) => self.say(format!("The theme keeps its name: {e}")),
            },
            Act::Font(n) => {
                let mut t = self.live.theme.clone();
                t.font = n;
                return self.save_theme(t);
            }
            Act::CopyTheme => {
                let mut t = self.live.theme.clone();
                let base = t.name.clone();
                t.name = (2..).map(|n| format!("{base}-{n}")).find(|n| !self.live.store.file(n).exists()).unwrap_or(base);
                self.say(format!("Now editing {}", t.name));
                self.save_theme(t);
                return self.act(Act::Go(if self.menu.as_ref().is_some_and(|m| m.page == Page::Edit) { Page::Rename } else { Page::Edit }));
            }
            Act::Plan(id) => {
                let _ = hidden("powercfg").args(["/setactive", &id]).status();
                for p in &mut self.plans {
                    p.2 = p.0 == id;
                }
            }
            Act::Remove(n) | Act::Insert(n, _) => {
                let mut l = self.cfg.layout.clone();
                match a {
                    Act::Insert(_, p) => l.insert(n.min(l.len()), p),
                    _ if n < l.len() => drop(l.remove(n)),
                    _ => {}
                }
                self.set_layout(layout::tidy(&l));
                // The page was about a piece that has moved by now.
                if let Some(m) = &mut self.menu
                    && matches!(m.page, Page::Piece(_))
                {
                    if !m.go_back() {
                        return self.close_menu();
                    }
                    m.forget_ahead();
                }
            }
            Act::Preset(n) => self.set_layout(layout::PRESETS[n].1.to_vec()),
            // Everything below is finished with the menu.
            a => {
                if self.menu.as_ref().is_some_and(|m| !m.keep) {
                    self.close_menu();
                }
                self.finish(a);
                return self.draw();
            }
        }
        self.refresh_menu();
    }

    fn finish(&mut self, a: Act) {
        match a {
            Act::App(id) => {
                if !win::open(&format!("shell:AppsFolder\\{id}"), "") {
                    self.say("Windows couldn't start that app");
                }
                match self.cfg.used.iter_mut().find(|u| u.0 == id) {
                    Some(u) => u.1 += 1,
                    None => self.cfg.used.push((id, 1)),
                }
                self.cfg.save();
            }
            Act::Open(file, args) => {
                if !win::open(&file, &args) {
                    self.say(format!("Windows couldn't open {file}"));
                }
            }
            Act::Tray(n) => {
                if let Some(t) = self.tray.icons.get(n) {
                    t.click(false, false);
                }
            }
            Act::Window(w) => self.reach(w),
            // SAFETY: asks politely, like clicking the X.
            Act::TakeTo(v, n) => self.to_desk(n, v),
            Act::CloseWindows(v) => v.iter().for_each(|w| unsafe {
                PostMessageW(*w, 0x10, 0, 0);
            }),
            Act::Pin(key) => {
                let pins = self.cfg.pins.get_or_insert_default();
                if let Some(i) = pins.iter().position(|p| p.key == key) {
                    pins.remove(i);
                } else if let Some(s) = self.slots.iter().find(|s| s.key == key) {
                    pins.push(Pin { name: s.name.clone(), open: s.open.clone(), key });
                }
                self.cfg.save();
                self.tick();
            }
            Act::Power(_) if self.preview => self.say("Power actions are off in the preview"),
            // SAFETY: without the force flag, so programs can still ask to save.
            Act::Power(p) => unsafe {
                match p {
                    Power::Lock => drop(LockWorkStation()),
                    Power::Sleep => drop(std::thread::spawn(|| SetSuspendState(0, 0, 0))),
                    Power::SignOut => drop(ExitWindowsEx(0, 0x8000_0000)),
                    Power::Restart => {
                        allow_shutdown();
                        ExitWindowsEx(2, 0x8000_0000);
                    }
                    Power::Shutdown => {
                        allow_shutdown();
                        ExitWindowsEx(8, 0x8000_0000);
                    }
                }
            },
            Act::Mixer => self.open_mixer(),
            Act::Symbol(key, to) => {
                self.cfg.symbols.retain(|a| a.0 != key);
                self.cfg.symbols.extend(to.map(|n| (key, n)));
                self.cfg.save();
                self.name_symbols();
                self.draw();
                self.refresh_menu();
            }
            Act::Section(key, Some(n)) => {
                self.set_section(&key, n, None);
                self.tick();
            }
            Act::Section(key, None) => {
                let l = &self.cfg.layout;
                let own = self.cfg.group(&key);
                // Right after the section it is in now.
                let end = l.iter().position(|p| p.apps() == Some(own)).and_then(|i| layout::runs(l).into_iter().find(|r| r.contains(&i))).map_or(l.len(), |r| r.end);
                if let Some(n) = layout::free_group(l) {
                    let mut l = l.clone();
                    l.splice(end..end, [Piece::Edge, Piece::Group(n), Piece::Edge]);
                    self.new_section(&key, n, layout::tidy(&l));
                }
                self.tick();
            }
            Act::Copy(s) => {
                fileops::clip_text(self.bars.first().map_or(0, |b| b.hwnd), &s);
                self.say(format!("Copied {s}"));
            }
            Act::Update => self.update_now(),
            Act::Restart => self.restart(),
            Act::Quit => self.quit(),
            _ => {}
        }
    }

    fn new_section(&mut self, key: &str, n: u8, l: Vec<Piece>) {
        self.cfg.app_groups.retain(|g| g.0 != key);
        self.cfg.app_groups.push((key.to_owned(), n));
        self.set_layout(l);
    }

    /// Not in the middle of something, and not over a full-screen program.
    fn look_for_update(&mut self) {
        if self.menu.is_some() || self.held.is_some() || self.bars.iter().any(|b| b.hidden) {
            return;
        }
        match self.update.look() {
            update::News::None => {}
            update::News::Ready => self.restart(),
            update::News::Broken => self.reject_update(),
        }
    }

    /// Starts the program file again, whatever version it is by now.
    fn restart(&mut self) {
        let mut c = self.successor();
        if self.preview {
            c.arg("--preview");
        }
        c.arg("--after").arg(std::process::id().to_string()).args(self.guards.iter().map(|g| g.to_string()));
        match c.spawn() {
            Ok(_) => self.quit(),
            Err(e) => self.say(format!("Can't restart: {e}")),
        }
    }

    fn quit(&mut self) {
        self.close_menu();
        self.with_mixer(|s| s.close_menu());
        for b in std::mem::take(&mut self.bars) {
            self.reserve(&b, false);
            // SAFETY: our own window.
            unsafe { DestroyWindow(b.hwnd) };
        }
        self.give_taskbar();
        if !self.preview {
            desktop::plain_windows();
            desktop::plain_titles();
            desktop::solid_windows();
        }
        // SAFETY: ends the message loop.
        unsafe { PostQuitMessage(0) };
    }

    // ---- input ----

    fn key(&mut self, key: u32) {
        let Some(m) = &mut self.menu else { return };
        if m.tabbed() {
            // SAFETY: a plain query. 0x11 = Ctrl, 0x10 = Shift.
            let down = |k| unsafe { GetKeyState(k) } < 0;
            let adjusts = matches!(m.items.get(m.sel).map(|i| &i.more), Some(More::Arrows(_) | More::Slider(..)));
            match key {
                0x09 if down(0x11) => m.next_tab(if down(0x10) { -1 } else { 1 }),
                0x09 => m.on_tabs = !m.on_tabs,
                0x26 | 0x28 if m.on_tabs => m.next_tab(if key == 0x26 { -1 } else { 1 }),
                0x27 | 0x0D if m.on_tabs => m.on_tabs = false,
                0x25 if m.on_tabs => return,
                0x25 if !adjusts && m.text.is_empty() && !m.page.below() => m.on_tabs = true,
                _ => return self.row_key(key),
            }
            return self.refresh_menu();
        }
        self.row_key(key);
    }

    fn row_key(&mut self, key: u32) {
        // Some mice send their side buttons as these keys.
        if matches!(key, 0xA6 | 0xA7) {
            return self.travel(key == 0xA7);
        }
        let Some(m) = &mut self.menu else { return };
        if key == 0x2E
            && let Some(Item { act: Act::Listen(k), more: More::Keys(Caps::Set(_) | Caps::Changed(_)), .. }) = m.items.get(m.sel)
        {
            let k = k.clone();
            return self.undo_key(&k);
        }
        if let (Some(More::Play(..)), 0x25 | 0x27) = (m.items.get(m.sel).map(|i| &i.more), key) {
            return self.act(Act::Media(if key == 0x25 { media::Do::Previous } else { media::Do::Next }));
        }
        if let Some(Item { more: More::Dots(v), .. }) = m.items.get(m.sel) {
            let at = m.dot.min(v.len() - 1);
            match key {
                0x25 | 0x27 => {
                    m.dot = (at as isize + if key == 0x25 { -1 } else { 1 }).rem_euclid(v.len() as isize) as usize;
                    return self.refresh_menu();
                }
                0x0D => {
                    let c = v[at];
                    return self.act(Act::Shade(c));
                }
                _ => {}
            }
        }
        if let (Some(Item { more: More::Edit, act: Act::Theme(n), .. }), 0x27) = (m.items.get(m.sel), key) {
            let n = n.clone();
            return self.act(Act::EditTheme(n));
        }
        let change = match (m.items.get(m.sel).map(|i| &i.more), key) {
            (Some(More::Arrows(f) | More::Slider(f, _)), 0x25) => Some((*f, -1)),
            (Some(More::Arrows(f) | More::Slider(f, _)), 0x27) => Some((*f, 1)),
            _ => None,
        };
        if let Some((f, by)) = change {
            return self.change(f, by);
        }
        match key {
            0x25..=0x28 if m.home() => m.walk([-1, 0, 1, 0][key as usize - 0x25], [0, -1, 0, 1][key as usize - 0x25], &self.live.theme),
            0x26 => m.step(-1),
            0x28 | 0x09 => m.step(1),
            0x21 => m.step(-9),
            0x22 => m.step(9),
            0x1B | 0x25 => {
                if (key == 0x1B || m.text.is_empty()) && !m.go_back() && key == 0x1B {
                    return self.close_menu();
                }
            }
            0x0D => {
                if let Some(a) = m.act_at(m.sel) {
                    return self.act(a);
                }
            }
            _ => return,
        }
        self.refresh_menu();
    }

    fn char(&mut self, c: char) {
        let Some(m) = self.menu.as_mut().filter(|m| m.typed()) else { return };
        match c {
            '\u{8}' => {
                if m.text.pop().is_none() {
                    m.go_back();
                }
            }
            // Ctrl+V.
            '\u{16}' => {
                let s = fileops::clipped_text(m.hwnd).unwrap_or_default();
                m.text.extend(s.lines().next().unwrap_or_default().trim().chars().filter(|c| !c.is_control()).take(100));
            }
            // Ctrl+Backspace clears the line.
            '\u{7f}' => m.text.clear(),
            c if !c.is_control() => m.text.push(c),
            _ => return,
        }
        m.sel = 0;
        m.on_tabs = false;
        self.refresh_menu();
    }

    fn bar_click(&mut self, i: usize, hit: Hit, b: Button) {
        let anchor = Some((self.bars[i].spot(hit), self.cfg.side));
        // The same click that closed the menu must not open it again.
        let fresh = self.menu_closed.elapsed() > Duration::from_millis(250);
        match (hit, b) {
            (Hit::App(n), _) => {
                let Some(s) = self.slots.get(n).cloned() else { return };
                match b {
                    Button::Right if fresh => self.open_menu(Page::Slot(s.key), anchor),
                    Button::Left if s.windows.is_empty() => self.finish(Act::Open(s.open, String::new())),
                    Button::Left => match s.next(self.active) {
                        Some(w) => self.reach(w),
                        // SAFETY: 6 = minimise.
                        None => unsafe {
                            ShowWindow(self.active, 6);
                        },
                    },
                    Button::Middle => self.finish(Act::Open(s.open, String::new())),
                    _ => {}
                }
            }
            (Hit::Tray(n), Button::Left | Button::Right | Button::Double) => {
                if let Some(t) = self.tray.icons.get(n) {
                    t.click(b == Button::Right, b == Button::Double);
                }
            }
            (Hit::Desk(n), Button::Left | Button::Double) => self.to_desk(n, vec![]),
            (Hit::Desk(_), Button::Right) if fresh => {
                if let Some(n) = self.cfg.layout.iter().position(|p| *p == Piece::Desks) {
                    self.open_menu(Page::Piece(n), anchor);
                }
            }
            (Hit::Piece(n), Button::Right) if fresh => self.open_menu(Page::Piece(n), anchor),
            (Hit::Piece(n), b) => match (self.cfg.layout.get(n), b) {
                (Some(Piece::Menu), Button::Left) if fresh => self.open_menu(Page::Root, anchor),
                (Some(Piece::Power | Piece::Battery), Button::Left) if fresh => self.open_menu(Page::Power, anchor),
                (Some(Piece::Tray), Button::Left) if fresh => self.open_menu(Page::Tray, anchor),
                (Some(Piece::Volume), Button::Middle) => self.mute(),
                (Some(Piece::Music), Button::Middle) => self.media(media::Do::PlayPause),
                (Some(Piece::Music), Button::Left) if fresh => self.open_menu(Page::Music, anchor),
                (Some(Piece::Volume), Button::Left) if fresh => self.open_menu(Page::Volume, anchor),
                (Some(Piece::Network), Button::Left) if fresh => self.open_menu(Page::Network, anchor),
                (Some(p), Button::Left) if p.perf() => self.finish(Act::Open("taskmgr.exe".into(), String::new())),
                (Some(Piece::Clock), Button::Left) if fresh => self.open_menu(Page::Calendar(0), anchor),
                _ => {}
            },
            _ => {}
        }
        self.draw();
    }

    /// Where the thing being dragged would land, and where to mark that. Like
    /// everything about dragging, `x` goes along the bar, also when it's upright.
    fn landing(&self, h: &Held, x: i32) -> Option<(Place, i32)> {
        let b = &self.bars[h.bar];
        let here = b.point(x);
        let l = &self.cfg.layout;
        let anywhere = || layout::target(l, &b.spans, x).map(|(to, land, mark)| (Place::Piece(to, land), mark));
        match h.hit {
            Hit::App(i) if self.slots.get(i).is_some_and(|s| !s.windows.is_empty()) && let Some(Hit::Desk(n)) = b.at(here.0, here.1) => {
                // Its windows go to that workspace.
                let r = b.spot(Hit::Desk(n));
                Some((Place::Desk(n), b.along((r.l + r.r) / 2 - b.rect.l, (r.t + r.b) / 2 - b.rect.t)))
            }
            Hit::App(_) => {
                // On a section of apps it joins them there, on another part it
                // goes next to that, and anywhere else it gets its own section.
                let near = |i: usize, d: i32| b.spans.get(i).is_some_and(|s| s.1 > s.0 && x >= s.0 - d && x < s.1 + d);
                let other = (0..l.len()).any(|i| near(i, 0) && l[i].apps().is_none() && !l[i].loose());
                let row = (0..l.len()).filter(|i| l[*i].apps().is_some()).find(|i| near(*i, if other { 0 } else { 6 }));
                match row.and_then(|i| l[i].apps()) {
                    Some(g) => b.between(|h| if let Hit::App(i) = h { self.slots.get(i).filter(|s| self.cfg.group(&s.key) == g).map(|_| i) } else { None }, x).map(|(n, mark)| (Place::Apps(g, n), mark)),
                    // Between two sections it doesn't join either of them.
                    None => anywhere().map(|(place, mark)| match place {
                        Place::Piece(to, Land::Join) if !other => (Place::Piece(to, Land::Alone), mark),
                        p => (p, mark),
                    }),
                }
            }
            Hit::Tray(_) => b.between(|h| if let Hit::Tray(i) = h { Some(i) } else { None }, x).map(|(n, mark)| (Place::Tray(n), mark)),
            Hit::Piece(_) | Hit::Desk(_) => anywhere(),
        }
    }

    fn drag(&mut self, x: i32) {
        let Some(mut h) = self.held.take() else { return };
        let b = &self.bars[h.bar];
        if h.moved || (x - h.from).abs() as f32 > 6.0 * b.monitor.scale {
            h.moved = true;
            // The numbers move together.
            if let (Hit::Desk(_), Some(n)) = (h.hit, self.cfg.layout.iter().position(|p| *p == Piece::Desks)) {
                h.hit = Hit::Piece(n);
            }
            // A line would cover the number of a workspace.
            let mark = self.landing(&h, x).filter(|l| !matches!(l.0, Place::Desk(_))).map(|l| l.1);
            self.bars[h.bar].carry = Some(Carry { hit: h.hit, at: x, mark });
            if let Some(t) = &mut self.tip {
                t.hide();
            }
        }
        self.held = Some(h);
        self.draw();
    }

    /// Ends a drag. False when the mouse never moved, so it was a click.
    fn drop_at(&mut self, x: i32) -> bool {
        let Some(h) = self.held.take() else { return false };
        // SAFETY: gives back what the button press took.
        unsafe { ReleaseCapture() };
        if !h.moved {
            return false;
        }
        let place = self.landing(&h, x);
        self.bars[h.bar].carry = None;
        self.bars[h.bar].hover = None;
        fn shift(v: &mut Vec<String>, from: usize, to: usize) {
            let x = v.remove(from);
            v.insert((if to > from { to - 1 } else { to }).min(v.len()), x);
        }
        match (h.hit, place) {
            (Hit::Piece(i), Some((Place::Piece(to, land), _))) if i < self.cfg.layout.len() => {
                let l = layout::put(&self.cfg.layout, i, to, land);
                self.own_places();
                self.set_layout(l);
            }
            (Hit::App(i), Some((place, _))) if i < self.slots.len() => {
                let key = self.slots[i].key.clone();
                let own = self.cfg.group(&key);
                let l = self.cfg.layout.clone();
                match place {
                    Place::Apps(g, n) => self.set_section(&key, g, Some(n)),
                    Place::Piece(to, land) => {
                        let alone = own > 0 && self.cfg.app_groups.iter().filter(|g| g.1 == own).count() == 1;
                        if let (true, Some(at)) = (alone, l.iter().position(|p| *p == Piece::Group(own))) {
                            self.set_layout(layout::put(&l, at, to, land));
                        } else if let Some(n) = layout::free_group(&l) {
                            let from = l.len();
                            let l = [l, vec![Piece::Group(n)]].concat();
                            self.new_section(&key, n, layout::put(&l, from, to, land));
                        } else {
                            self.say("There is no room for another section of apps");
                        }
                    }
                    Place::Desk(n) => self.to_desk(n, self.slots[i].windows.clone()),
                    Place::Tray(_) => {}
                }
            }
            (Hit::Tray(i), Some((Place::Tray(to), _))) => {
                let v = View { cfg: &self.cfg, t: &self.live.theme, slots: &[], tray: &self.tray, status: &self.status, active: 0, title: "" };
                let shown = v.tray_icons();
                if let Some(from) = shown.iter().position(|n| *n == i) {
                    // One program can have several icons; they stay together.
                    let mut names: Vec<String> = shown.iter().map(|n| self.tray.icons[*n].program.clone()).collect();
                    shift(&mut names, from, to);
                    names.extend(self.cfg.tray_on_bar.iter().filter(|p| !shown.iter().any(|n| self.tray.icons[*n].program == **p)).cloned());
                    let mut seen = vec![];
                    names.retain(|n| !seen.contains(n) && { seen.push(n.clone()); true });
                    self.cfg.tray_on_bar = names;
                    self.cfg.save();
                }
            }
            _ => {}
        }
        self.tick();
        true
    }

    /// One page back or forward.
    fn travel(&mut self, ahead: bool) {
        self.listen(None);
        // Not while something is being dragged.
        let Some(m) = self.menu.as_mut().filter(|m| m.sizing.is_none() && m.sliding.is_none() && m.scrolling.is_none() && m.moving.is_none()) else { return };
        if if ahead { m.forward() } else { m.leave() } {
            let p = cursor();
            m.hover(p.x - m.rect.l, p.y - m.rect.t, &self.live.theme);
        }
        self.refresh_menu();
    }

    fn menu_click(&mut self, b: Button, x: i32, y: i32) {
        let listening = self.listening.clone();
        self.listen(None);
        let Some(m) = &mut self.menu else { return };
        if m.sizing.is_some() {
            m.sized(&self.live.theme);
            self.cfg.menu_sizes = m.sizes;
            self.cfg.save();
            // SAFETY: gives back what the button press took.
            unsafe { ReleaseCapture() };
            return self.refresh_menu();
        }
        if std::mem::take(&mut m.pressed) | m.moving.take().is_some() | m.scrolling.take().is_some() | m.sliding.take().is_some() {
            // SAFETY: gives back what the button press took.
            unsafe { ReleaseCapture() };
            if let Some(to) = self.seeking.take() {
                self.seek(to);
            }
            return self.refresh_menu();
        }
        if let Some(n) = m.tab_at(x, y, &self.live.theme) {
            m.on_tabs = false;
            m.switch(menu::TABS[n].0.clone());
            return self.refresh_menu();
        }
        if m.on_title(x, y, &self.live.theme).1 {
            return self.close_menu();
        }
        let Some((i, spot)) = m.at(x, y, &self.live.theme) else { return self.refresh_menu() };
        m.sel = i;
        m.on_tabs = false;
        let Some(item) = m.items.get(i).cloned() else {
            return if let Some(a) = m.act_at(i) { self.act(a) };
        };
        match (spot, item.more) {
            (Spot::Less, More::Arrows(f)) => self.change(f, -1),
            (Spot::More, More::Arrows(f)) => self.change(f, 1),
            (Spot::Less, More::Play(..)) => self.act(Act::Media(media::Do::Previous)),
            (Spot::More, More::Play(..)) => self.act(Act::Media(media::Do::Next)),
            (Spot::Pin, More::Pin(p, on)) => {
                self.cfg.tray_on_bar.retain(|x| *x != p);
                if !on {
                    self.cfg.tray_on_bar.push(p);
                }
                self.cfg.save();
                self.draw();
                self.refresh_menu();
            }
            (Spot::Pin, More::Edit) => {
                if let Act::Theme(n) = item.act {
                    self.act(Act::EditTheme(n));
                }
            }
            (Spot::Dot(n), More::Dots(v)) => self.act(Act::Shade(v[n])),
            (Spot::Undo, _) => {
                if let Act::Listen(k) = item.act {
                    self.undo_key(&k);
                }
            }
            // A second click on the same shortcut only stops the waiting.
            (_, More::Keys(_)) if matches!(&item.act, Act::Listen(k) if listening.as_ref() == Some(k)) => self.refresh_menu(),
            // A number is set with its slider, not by touching its name. The
            // name of a sound turns it off and on.
            (Spot::Row, More::Slider(..)) if !matches!(item.act, Act::Change(_)) => self.act(item.act),
            (Spot::Slide(_), _) | (Spot::Row, More::Slider(..)) => self.refresh_menu(),
            _ => match (item.act, b) {
                (Act::Tray(n), Button::Right) => {
                    self.close_menu();
                    if let Some(t) = self.tray.icons.get(n) {
                        t.click(true, false);
                    }
                }
                (a, _) => self.act(a),
            },
        }
    }

    fn slide(&mut self, x: i32) {
        let Some(m) = &self.menu else { return };
        if let Some(More::Slider(f, _)) = m.sliding.and_then(|i| m.items.get(i)).map(|i| i.more.clone())
            && let Some((lo, hi, _)) = Self::range(f)
        {
            let at = m.along(f, x, &self.live.theme);
            self.set_value(f, lo + (hi - lo) * at);
        }
    }

    /// Events of the volume window go through the same code as menus.
    fn handle(&mut self, e: Ev) {
        let from = match e {
            Ev::Move(w, ..) | Ev::Leave(w) | Ev::Down(w, ..) | Ev::Click(w, ..) | Ev::Wheel(w, _) | Ev::Side(w, _) | Ev::Paint(w) | Ev::Inactive(w) => w,
            // SAFETY: no arguments.
            Ev::Key(_) | Ev::Char(_) => unsafe { GetForegroundWindow() },
            _ => 0,
        };
        if from != 0 && self.mixer.as_ref().is_some_and(|m| m.hwnd == from) {
            self.with_mixer(|s| s.handle_one(e));
        } else {
            self.handle_one(e);
        }
    }

    fn handle_one(&mut self, e: Ev) {
        let bar = |s: &Self, w: H| s.bars.iter().position(|b| b.hwnd == w);
        let is_menu = |s: &Self, w: H| s.menu.as_ref().is_some_and(|m| m.hwnd == w);
        match e {
            Ev::Tick => self.tick(),
            Ev::Beat => self.beat(),
            Ev::Rest => self.rest(),
            Ev::Mouse => self.auto_hide(),
            Ev::Bind(n) => self.run_bind(n),
            Ev::Caught(mods, key) => self.caught(mods, key),
            Ev::Foreground(w) => self.foreground(w),
            Ev::Inactive(w) if is_menu(self, w) => {
                if self.menu.as_ref().is_some_and(|m| !m.keep) {
                    self.close_menu();
                }
            }
            Ev::Paint(w) => {
                if let Some(i) = bar(self, w) {
                    self.bars[i].repaint();
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w) {
                    m.repaint();
                } else if let Some(t) = self.tip.as_mut().filter(|t| t.hwnd == w) {
                    t.repaint();
                }
            }
            Ev::Down(w, x, y) => {
                if let Some(bar) = bar(self, w) {
                    if let Some(hit) = self.bars[bar].at(x, y) {
                        self.held = Some(Held { bar, hit, from: self.bars[bar].along(x, y), moved: false });
                        // SAFETY: our own window; given back on release.
                        unsafe { SetCapture(w) };
                    }
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w && m.edges(x, y) != 0) {
                    m.sizing = Some(m.edges(x, y));
                    // SAFETY: our own window; given back on release.
                    unsafe { SetCapture(w) };
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w && m.on_back(x, y, &self.live.theme)) {
                    // On the press, not the release, so it feels immediate.
                    m.pressed = true;
                    // SAFETY: as above.
                    unsafe { SetCapture(w) };
                    self.travel(false);
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w)
                    && m.grab(x, y, &self.live.theme)
                {
                    // SAFETY: our own window; given back on release.
                    unsafe { SetCapture(w) };
                    self.refresh_menu();
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w && m.on_title(x, y, &self.live.theme) == (true, false)) {
                    m.moving = Some((x, y));
                    // SAFETY: as above.
                    unsafe { SetCapture(w) };
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w)
                    && let Some((i, Spot::Slide(_))) = m.at(x, y, &self.live.theme)
                {
                    m.sel = i;
                    m.sliding = Some(i);
                    // SAFETY: as above.
                    unsafe { SetCapture(w) };
                    self.slide(x);
                }
            }
            Ev::Move(w, x, y) if self.held.is_some() && let Some(i) = bar(self, w) => self.drag(self.bars[i].along(x, y)),
            Ev::Move(w, ..) if is_menu(self, w) && self.menu.as_ref().is_some_and(|m| m.sizing.is_some()) => {
                let p = self.pretend.unwrap_or_else(cursor);
                if self.menu.as_mut().is_some_and(|m| m.resize(p, &self.live.theme)) {
                    self.refresh_menu();
                }
            }
            Ev::Move(w, x, _) if is_menu(self, w) && self.menu.as_ref().is_some_and(|m| m.sliding.is_some()) => self.slide(x),
            Ev::Move(w, _, y) if is_menu(self, w) && self.menu.as_ref().is_some_and(|m| m.scrolling.is_some()) => {
                if let Some(m) = &mut self.menu {
                    m.pull(y, &self.live.theme);
                }
                self.refresh_menu();
            }
            Ev::Move(w, ..) if is_menu(self, w) && self.menu.as_ref().is_some_and(|m| m.moving.is_some()) => {
                if let Some(m) = &mut self.menu {
                    let (p, (dx, dy)) = (cursor(), m.moving.unwrap_or_default());
                    m.move_to(p.x - dx, p.y - dy);
                }
            }
            Ev::Move(w, x, y) => {
                if let Some(i) = bar(self, w) {
                    if self.bars[i].folded {
                        return self.auto_hide();
                    }
                    let hit = self.bars[i].at(x, y);
                    if hit != self.bars[i].hover {
                        self.bars[i].hover = hit;
                        track_leave(w);
                        self.draw();
                    }
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w)
                    && m.mouse_moved()
                {
                    let edges = m.edges(x, y);
                    let shape = match edges {
                        0 => ARROW,
                        e if e == menu::LEFT | menu::TOP || e == menu::RIGHT | menu::BOTTOM => 32642,
                        e if e == menu::RIGHT | menu::TOP || e == menu::LEFT | menu::BOTTOM => 32643,
                        e if e & (menu::LEFT | menu::RIGHT) != 0 => 32644,
                        _ => 32645,
                    };
                    if POINTER.replace(shape) != shape {
                        pointer(shape);
                    }
                    let lit = m.over_bar(x, &self.live.theme) | m.hover(x, y, &self.live.theme);
                    let new = m.at(x, y, &self.live.theme).filter(|a| a.0 != m.sel || m.on_tabs);
                    if let Some((i, _)) = new {
                        m.sel = i;
                        m.on_tabs = false;
                    }
                    if lit || new.is_some() {
                        track_leave(w);
                        m.draw(&self.live.theme, &mut self.icons);
                    }
                }
            }
            Ev::Leave(w) => {
                if let Some(i) = bar(self, w) {
                    self.bars[i].hover = None;
                    self.draw();
                } else if let Some(m) = self.menu.as_mut().filter(|m| m.hwnd == w)
                    && m.over_bar(-1, &self.live.theme) | m.hover(-1, -1, &self.live.theme)
                {
                    m.draw(&self.live.theme, &mut self.icons);
                }
            }
            Ev::Click(w, b, x, y) => {
                if let Some(i) = bar(self, w) {
                    if self.held.is_some() && !matches!(b, Button::Left | Button::Double) {
                        // Any other button calls a drag off.
                        self.held = None;
                        self.bars[i].carry = None;
                        // SAFETY: gives back what the button press took.
                        unsafe { ReleaseCapture() };
                        return self.draw();
                    }
                    if b == Button::Left && self.drop_at(self.bars[i].along(x, y)) {
                        return;
                    }
                    match self.bars[i].at(x, y) {
                        Some(hit) => self.bar_click(i, hit, b),
                        None if b == Button::Right => {
                            let (r, p) = (self.bars[i].rect, cursor());
                            let at = if self.cfg.side.upright() { Rect { t: p.y, b: p.y + 1, ..r } } else { Rect { l: p.x, r: p.x + 1, ..r } };
                            self.open_menu(Page::Bar, Some((at, self.cfg.side)));
                        }
                        None => {}
                    }
                } else if is_menu(self, w) && b != Button::Double {
                    self.menu_click(b, x, y);
                }
            }
            Ev::Side(w, ahead) if is_menu(self, w) => self.travel(ahead),
            Ev::Wheel(w, by) => {
                if let Some(i) = bar(self, w) {
                    let over = self.bars[i].hover;
                    if let Some(Hit::Desk(_)) = over {
                        // Down is to the right, and it stops at the ends.
                        let d = self.status.desks;
                        let to = (d.now as i32 - by.signum()).clamp(0, d.shown() as i32 - 1) as usize;
                        if to != d.now {
                            self.to_desk(to, vec![]);
                        }
                    }
                    if let Some(Hit::Piece(n)) = over
                        && self.cfg.layout.get(n) == Some(&Piece::Music)
                    {
                        let v = self.value(Field::Player) as i32 + by * 2;
                        self.player_volume(Some(v.clamp(0, 100) as u32), None);
                    }
                    if let Some(Hit::Piece(n)) = over
                        && self.cfg.layout.get(n) == Some(&Piece::Volume)
                    {
                        self.volume(by * 2);
                    }
                } else if self.menu.as_ref().is_some_and(|m| matches!(m.page, Page::Calendar(_))) {
                    self.change(Field::Month, -by as isize);
                } else if let Some(m) = &mut self.menu {
                    m.wheel(if by > 0 { -3 } else { 3 }, &self.live.theme);
                    self.refresh_menu();
                }
            }
            Ev::Key(k) => self.key(k),
            Ev::Char(c) => self.char(c),
            // Windows also says so when nothing changed, as when a game takes
            // the screen for itself.
            Ev::Screens => {
                if self.screens != (monitors(), self.cfg.all_monitors) {
                    self.restyle();
                }
            }
            Ev::Tray(b) => {
                // SAFETY: our own copies, freed once they are replaced.
                let old = self.tray.message(&b, |i| unsafe { if is_icon(i) { CopyIcon(i) } else { 0 } });
                for i in old {
                    self.icons.forget(&Source::Handle(i));
                    unsafe { DestroyIcon(i) };
                }
                self.draw();
            }
            Ev::TaskbarShown => {
                // Our own broadcast ends up here too. Hiding twice is harmless.
                if self.old_taskbar.is_some() {
                    desktop::keep_hidden();
                }
            }
            Ev::Popup(w) if !self.preview && self.cfg.theme_windows => desktop::style_window(w, true, false, &self.live.theme),
            Ev::Quit => self.quit(),
            _ => {}
        }
    }

    /// `--do "menu; type dis; wait 500; key 40; look"` for checking by hand.
    fn run_script(&mut self) {
        while Instant::now() >= self.script_at {
            let Some(step) = self.script.pop_front() else { return };
            let (what, arg) = step.split_once(' ').unwrap_or((&step, ""));
            match what {
                "wait" => self.script_at = Instant::now() + Duration::from_millis(arg.parse().unwrap_or(500)),
                "menu" => self.open_menu(Page::Root, None),
                "type" => arg.chars().for_each(|c| self.char(c)),
                "key" => self.key(arg.parse().unwrap_or(0)),
                "app" => {
                    if let Some(s) = self.slots.iter().position(|s| s.name.eq_ignore_ascii_case(arg)) {
                        self.bar_click(0, Hit::App(s), Button::Right);
                    }
                }
                // Mouse work on the first bar: "drag 40 900", "click 20", "right 20".
                "drag" => {
                    let (a, b) = arg.split_once(' ').map_or((0, 0), |(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)));
                    let (w, a, b) = (self.bars[0].hwnd, self.bars[0].point(a), self.bars[0].point(b));
                    self.handle(Ev::Down(w, a.0, a.1));
                    self.handle(Ev::Move(w, b.0, b.1));
                    self.handle(Ev::Click(w, Button::Left, b.0, b.1));
                }
                // Pins or unpins as the switch does, with a tray window like the real one.
                "pin" => {
                    if self.tray_window == 0 {
                        self.tray_window = create("Shell_TrayWnd", "", 0x0800_0088, Rect::default());
                        // SAFETY: our own window.
                        unsafe { SetWindowPos(self.tray_window, TOPMOST, 0, 0, 0, 0, 0x13) };
                    }
                    self.real_room = true;
                    self.toggle(Toggle::AutoHide);
                }
                // Lets a preview fade the windows of one program, and only those.
                "only" => self.only = arg.parse().ok(),
                "front" => self.active = arg.parse().unwrap_or(0),
                "rest" => self.set_value(Field::Rest, arg.parse().unwrap_or(100.0)),
                "mouse" => self.pretend = arg.split_once(' ').and_then(|(a, b)| Some(Point { x: a.parse().ok()?, y: b.parse().ok()? })),
                "hold" => {
                    let (a, b) = arg.split_once(' ').map_or((0, 0), |(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)));
                    let (w, a, b) = (self.bars[0].hwnd, self.bars[0].point(a), self.bars[0].point(b));
                    self.handle(Ev::Down(w, a.0, a.1));
                    self.handle(Ev::Move(w, b.0, b.1));
                }
                "click" | "right" => {
                    let (w, p) = (self.bars[0].hwnd, self.bars[0].point(arg.parse().unwrap_or(0)));
                    self.handle(Ev::Click(w, if what == "click" { Button::Left } else { Button::Right }, p.0, p.1));
                }
                // Stand-ins, because the real icons only come to the real shell.
                #[cfg(debug_assertions)]
                "tray" => {
                    for (n, s) in self.slots.clone().iter().enumerate() {
                        let Some(w) = s.windows.first() else { continue };
                        let mut b = vec![0u8; 964];
                        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
                        put(0, 0x3475_3423);
                        put(12, *w as u32);
                        put(16, n as u32);
                        put(20, 7);
                        put(28, big_icon(*w) as u32);
                        for (i, c) in s.name.encode_utf16().enumerate() {
                            b[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
                        }
                        self.handle(Ev::Tray(b));
                    }
                }
                "piece" => {
                    if let Some(n) = Piece::parse(arg).and_then(|p| self.cfg.layout.iter().position(|x| *x == p)) {
                        self.bar_click(0, Hit::Piece(n), Button::Left);
                    }
                }
                "page" => {
                    let p = match arg { "bar" => Page::Bar, "windows" => Page::Windows, "arrange" => Page::Arrange, "look" => Page::Look, "volume" => Page::Volume, "apps" => Page::Apps, "keys" => Page::Keys, "defaults" => Page::Defaults, "themes" => Page::Theme, "edit" => Page::Edit, "fonts" => Page::Fonts, "accent2" => Page::Shade(Slot::Accent2), "accent3" => Page::Shade(Slot::Accent3), "music" => Page::Music, "ambience" => Page::Ambience, "move" => Page::TakeTo(self.slots.iter().find(|s| !s.windows.is_empty()).map_or(String::new(), |s| s.key.clone())), _ => Page::Settings };
                    self.open_menu(p, None);
                }
                "mixer" => self.open_mixer(),
                "update" => self.update_now(),
                // The mouse's side buttons, over the open menu.
                "back" | "forward" => {
                    if let Some(w) = self.menu.as_ref().map(|m| m.hwnd) {
                        // SAFETY: our own window; the same message a mouse sends.
                        unsafe { PostMessageW(w, 0x020B, if what == "back" { 1 << 16 } else { 2 << 16 }, 0) };
                    }
                }
                // "caught Win+B": as if pressed for the shortcut being changed.
                "caught" => {
                    if let Some((mods, key)) = keys::parse(arg).or((arg == "Esc").then_some((0, 0x1B))) {
                        self.handle(Ev::Caught(mods, key));
                    }
                }
                // "size 1500 900": drags the menu's corner there.
                "size" => {
                    if let (Some(m), Some(p)) = (&self.menu, arg.split_once(' ').and_then(|(a, b)| Some(Point { x: a.parse().ok()?, y: b.parse().ok()? }))) {
                        let (w, r) = (m.hwnd, m.rect);
                        self.handle(Ev::Down(w, r.w() - 3, r.h() - 3));
                        self.pretend = Some(p);
                        self.handle(Ev::Move(w, 0, 0));
                        self.pretend = None;
                        self.handle(Ev::Click(w, Button::Left, 0, 0));
                    }
                }

                // "in 380 200": a click inside the open menu.
                "in" => {
                    let (x, y) = arg.split_once(' ').map_or((0, 0), |(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)));
                    if let Some(w) = self.menu.as_ref().or(self.mixer.as_ref()).map(|m| m.hwnd) {
                        self.handle(Ev::Down(w, x, y));
                        self.handle(Ev::Click(w, Button::Left, x, y));
                    }
                }
                "quit" => self.quit(),
                _ => {}
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    match arg(0) {
        "--trial" => return updates::trial(&args[1..]),
        "--guard" => return desktop::guard(arg(1).parse().unwrap_or(0), arg(2).parse().ok()),
        "--restore" => {
            desktop::show_taskbar(0);
            desktop::plain_windows();
            desktop::plain_titles();
            desktop::solid_windows();
            let _ = desktop::restore_explorer();
            desktop::set_autostart(false);
            return;
        }
        // Asked of a new build before it takes over: does it start at all?
        "--check" => {
            dpi_aware();
            gfx::start();
            let _ = (Config::load(), Store::new().current());
            return;
        }
        _ => {}
    }
    if let Some(i) = args.iter().position(|a| a == "--after") {
        // The old copy's guard gives the taskbar back; only then take it.
        for p in args[i + 1..].iter().map_while(|p| p.parse().ok()) {
            wait_for(p, 10_000);
        }
    }
    let preview = arg(0) == "--preview";
    if !preview && !only_copy("SanctumShell") {
        return;
    }
    let script = args.iter().position(|a| a == "--do").map_or("", |i| arg(i + 1));
    dpi_aware();
    // SAFETY: start-up calls, once, on the only thread that has windows.
    unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
    gfx::start();
    register("SanctumBar", window_proc);
    register("SanctumMenu", window_proc);
    register("SanctumTip", window_proc);
    register("Shell_TrayWnd", tray_proc);
    let mut shell = Shell::new(preview, script);
    shell.begin();
    run_loop(|| {
        while let Some(e) = EVENTS.with_borrow_mut(|q| q.pop_front()) {
            shell.handle(e);
        }
        shell.look_behind();
    });
}

/// A window that fades when it isn't in use.
#[derive(Clone, Copy)]
struct Fading {
    w: H,
    /// Opacity while it's in use, and right now, in percent.
    usual: u8,
    level: f32,
    /// When it was last in use.
    used: Instant,
    /// Windows doesn't allow changing it.
    refused: bool,
}

impl Fading {
    /// The opacity one step of 30 ms later. Back quickly, away slowly, and only
    /// after a moment, so nothing flickers while the mouse goes to and fro.
    fn next(&self, rest: u8) -> f32 {
        let usual = self.usual as f32;
        let low = (usual * rest as f32 / 100.0).max(30.0);
        let to = if self.used.elapsed().as_millis() < 350 { usual } else { low };
        let whole = (usual - low).max(5.0);
        if to > self.level { (self.level + whole / 4.0).min(to) } else { (self.level - whole / 10.0).max(to) }
    }
}

/// A window, as far as hiding the bar goes.
#[derive(Clone, Copy, Default)]
struct Seen {
    rect: Rect,
    /// Maximised, and still with a frame.
    state: (bool, bool),
    active: bool,
    /// Always on top of others.
    top: bool,
    /// Can be seen through, as overlays of games are.
    clear: bool,
}

/// The windows on all screens, front first.
fn in_front(active: H) -> Vec<Seen> {
    let mut v: Vec<H> = win::windows().into_iter().filter(|w| *w == active || is_app_window(*w)).collect();
    if !v.contains(&active) {
        v.insert(0, active);
    }
    v.into_iter()
        .filter(|w| {
            // The desktop, and what Windows lays over it: Alt+Tab, Start, search.
            let desktop = matches!(class(*w).as_str(), "Progman" | "WorkerW" | "" | "XamlWindow" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame");
            // SAFETY: a plain query.
            !desktop && unsafe { IsIconic(*w) } == 0 && win::pid(*w) != std::process::id()
        })
        .map(|w| {
            let (mut rect, ex) = (Rect::default(), ex_style(w));
            // SAFETY: fills in one Rect.
            unsafe { GetWindowRect(w, &mut rect) };
            Seen { rect, state: maximised(w), active: w == active, top: ex & 0x8 != 0, clear: ex & 0x8_0020 != 0 }
        })
        .collect()
}

/// Whether something is full screen on this screen, in use or not.
fn covered(seen: &[Seen], screen: Rect, auto_hide: bool) -> bool {
    let full = |s: &Seen| fills(s.rect, screen, s.state, auto_hide);
    if seen.iter().any(|s| s.active && full(s)) {
        return true;
    }
    // Small windows that float over everything, and overlays, say nothing
    // about what is under them.
    let mut here = seen.iter().filter(|s| s.active || !s.top || (!s.clear && full(s)));
    here.find(|s| full(s) || screen.has((s.rect.l + s.rect.r) / 2, (s.rect.t + s.rect.b) / 2)).is_some_and(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fade_after_a_moment_and_come_back_quickly() {
        let mut f = Fading { w: 0, usual: 80, level: 80.0, used: Instant::now(), refused: false };
        assert_eq!(f.next(50), 80.0);
        f.used -= Duration::from_secs(1);
        let mut n = 0;
        while f.level > 40.0 {
            f.level = f.next(50);
            n += 1;
        }
        assert_eq!((f.level, n), (40.0, 10));
        f.used = Instant::now();
        for _ in 0..4 {
            f.level = f.next(50);
        }
        assert_eq!(f.level, 80.0);
        // Never so faint that a window gets lost.
        f = Fading { usual: 40, level: 40.0, used: Instant::now() - Duration::from_secs(1), ..f };
        (0..30).for_each(|_| f.level = f.next(30));
        assert_eq!(f.level, 30.0);
    }

    #[test]
    fn only_real_full_screen_hides_the_bar() {
        let screen = Rect::new(0, 0, 1920, 1080);
        let big = Rect::new(-8, -8, 1936, 1096);
        for auto_hide in [false, true] {
            assert!(!fills(big, screen, (true, true), auto_hide), "maximised");
            assert!(fills(screen, screen, (false, false), auto_hide), "a game or video");
            assert!(!fills(big, Rect::new(1920, 0, 1920, 1080), (false, false), auto_hide), "another screen");
        }
        assert!(fills(screen, screen, (true, false), false), "full screen, was maximised");
    }

    #[test]
    fn a_video_stays_alone_on_its_screen() {
        let (one, two) = (Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 1920, 1080));
        let video = Seen { rect: two, ..Seen::default() };
        let work = Seen { rect: Rect::new(100, 100, 800, 600), active: true, ..Seen::default() };
        let both = |v: &[Seen]| (covered(v, one, false), covered(v, two, false));
        assert_eq!(both(&[work, video]), (false, true), "working on the other screen");
        assert_eq!(both(&[Seen { active: true, ..video }, Seen { active: false, ..work }]), (false, true));
        let note = Seen { rect: Rect::new(2000, 100, 600, 400), ..Seen::default() };
        assert_eq!(both(&[work, note, video]), (false, false), "something is in front of the video");
        assert_eq!(both(&[Seen { top: true, ..note }, work, video]), (false, true), "a floating window");
        let overlay = Seen { rect: one, top: true, clear: true, ..Seen::default() };
        assert_eq!(both(&[overlay, work]), (false, false), "an overlay");
        let maximised = Seen { rect: Rect::new(1912, -8, 1936, 1096), state: (true, true), ..Seen::default() };
        assert_eq!(both(&[work, maximised, video]), (false, false));
        assert_eq!(both(&[]), (false, false));
    }

    /// Shows how the screens look right now.
    #[test]
    #[ignore = "depends on what is open"]
    fn what_is_full_screen_now() {
        dpi_aware();
        // SAFETY: a plain query.
        let seen = in_front(unsafe { GetForegroundWindow() });
        for s in &seen {
            println!("{:?} state {:?} active {} top {} clear {}", s.rect, s.state, s.active, s.top, s.clear);
        }
        for m in monitors() {
            println!("{:?} covered: {}", m.area, covered(&seen, m.area, false));
        }
    }

    #[test]
    fn power_plans_are_read_in_any_language() {
        let s = "\r\nExisting Power Schemes (* Active)\r\n----\r\nPower Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *\r\nGUID du mode : 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (Haute (perf))\r\n";
        let p = parse_plans(s);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].1.as_str(), p[0].2, p[1].1.as_str(), p[1].2), ("Balanced", true, "Haute (perf)", false));
    }
}
