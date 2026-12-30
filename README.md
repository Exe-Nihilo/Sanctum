# Sanctum

A small themed shell for Windows: a taskbar, a launcher and the master theme
that other apps follow. Written in Rust without any third-party libraries.

    .\build.ps1                            build, also while the shell is running
    .\build.ps1 -All                       and Satchel and Script after it
    target\release\sanctum.exe              run it
    target\release\sanctum.exe --preview    look only, changes nothing in Windows
    target\release\sanctum.exe --restore    undo every change made to Windows

## The programs around it

Each has a repository of its own, in a folder next to this one. The shell finds
them there.

    Satchel     file manager
    Script      terminal
    Grimoire    code editor

They and the shell use libraries from the `common` repository, which has to be in a
folder next to this one:

    kit      drawing, glass, Windows calls, file operations (Satchel, Script)
    theme    reads, writes and watches the master theme (all of them)
    icon     draws a program's icon while it is built (Satchel, Script)

After a change to one of these, build the programs that use it too.

## Use

- **Win+Enter** opens the menu. Type to find an app, a theme or a setting. The
  front page has your apps (the most used ones, the default apps, then what is
  pinned to the bar), the main pages below, and lock, sleep and power at the
  bottom. A larger menu shows more apps.
  Enter opens, Esc goes back, left and right change a value. Drag an edge or
  the dotted corner to change the size of the menu; it is remembered. The back
  and forward buttons of the mouse work in it too.
- **Settings** has tabs on the left. Typing there searches all of them. With the
  keyboard, Tab or Left goes to the tabs, and Ctrl+Tab to the next one.
- **Bar, by mouse**: click an app to switch or minimise, middle click for
  another window, right click for its windows and pinning. Drag anything to
  move it, the power button too. Dropped in the empty room between sections, it
  gets a section of its own. Right click any part for its options, or an empty
  spot for the bar settings.
- **App sections**: drag an app's icon off the row, into the room between two
  sections or anywhere that is free, and it gets a section of its own. Drop more
  apps on that one, or drag them back. The right-click menu does the same.
- **Volume**: click for volume, microphone and a dropdown with the device to
  play on; scroll to change it, middle click to mute. "Volume of each app" opens a small window
  that stays until it's closed. Clicking a name there turns that app off and on.
- **Music**: whatever plays in any program that tells Windows about it, such as
  a browser or Spotify. Small bars move with its loudness, next to its volume.
  Click for the cover, the buttons, the place in the song and the volume;
  scroll changes the volume, middle click pauses. Next and previous are gray
  when the program doesn't offer them.
- **Ambience**, in the music menu: rain, thunder, wind, waves, a stream, a
  fireplace, crickets, birds and wind chimes, all at once if you like. A click
  on a name turns it on or off, the slider sets how loud it is, and the top row
  does both for everything. The sounds are worked out while they play
  (`kit/src/ambience.rs` in `common`), so there are no files and nothing repeats. It goes on
  when the shell restarts itself, but never starts with Windows.
- **Network**: the connection, its address, and Wi-Fi networks to join or leave.
- **Clock**: a calendar. The arrows or the mouse wheel change the month.
- The cog at the bottom of these opens the matching page of Windows' settings.
- **Background apps**: the small arrow lists them by name. Click and right
  click work as on any tray icon; the pin keeps an icon on the bar.
- **Side of the screen**, in Settings > Bar: bottom, top, left or right. The marks
  of open windows are always next to the edge of the screen. On the left and the
  right the bar is upright: values go under their icons, the clock is in lines
  and the window title is turned.
- **Space**: "Space at the ends" and "Space between sections" are sliders in
  Settings > Bar.
- **Full screen**: a game or video hides the bar on its own screen, and the bar
  stays away while you work on another one. Win+Enter still opens the menu.
  Nothing of the shell is shown or moved above it, because some games then leave
  full screen and minimise. Full screen and maximised windows get no border.
- **New builds**: the shell watches its own file. A few seconds after a new build
  it checks that the build starts, then restarts into it. It waits while a menu
  is open or a program is full screen. "Restart the shell" is in Settings > General.
- **Quit** is in Settings > General. The Windows taskbar comes back when the
  shell ends, even after a crash: a second small process waits for that.

## Updates

Once a day Sanctum looks for a newer release on GitHub and says so. "Update to ..."
in the menu downloads it, checks its signature and puts it in place; the shell then
restarts into it, but not while a menu is open or a program is full screen. "Look for
updates once a day" in Settings > General turns the looking off. A shell built from
source is left alone and doesn't have these lines.

The old version starts the new one and watches it for half a minute. If the new one
crashes, hangs or shows no bar, the old one goes back to its place and says so.

To make a release:

1. Raise the version in `Cargo.toml`, commit it, and push it with a tag of the same
   version: `git tag v0.2.0`, then `git push origin master v0.2.0`.
2. GitHub tests and builds it and makes a draft under Releases. Download
   `sanctum.exe` from there.
3. `.\release.ps1 <the download>` signs it and writes `update.txt` next to it.
4. Add `update.txt` to the draft and publish it.

## Keybinds

Settings > Keybinds. Click a shortcut and press the new keys; Esc stops, and the
button at the end of the row clears it. Sanctum's own shortcuts come first.
Below them, folded, are those of Windows: change or turn off each one, and
choose what the Windows key does alone. A shortcut has one use at a time; a
message says what lost it.

This works while the shell runs and changes nothing in Windows, so quitting
brings everything back. Two limits: Win+L and Ctrl+Alt+Delete always belong to
Windows, and while a program that runs as administrator is in front, Windows
hides the keys from the shell, so changed Windows shortcuts act as usual.
Only the shortcuts in the list are looked for; nothing typed is stored.

## Workspaces

**Win+1** to **Win+4** go to a workspace, **Win+Shift+1** to **4** take the
window in front along. With the mouse: click a number on the bar, turn the wheel
over them, drag an app's icon onto a number, or right-click the app and choose
**Move to a workspace**. Numbers with windows are bright, empty ones quiet. The
keys can be changed in Settings > Keybinds; "Workspaces" is a part of the bar
like any other (`workspaces` in the layout).

They are Windows' own virtual desktops, so Task View shows them as well, and
nothing is lost when the shell stops. Numbers 1 to 4 are always shown and get
made on the first visit; up to nine are shown if there are more. Both monitors
switch together, because Windows does it that way. The bar lists the apps of every
workspace; the small mark under one is fainter for windows that are somewhere else.
A click goes there. When an app has windows here and elsewhere, the ones here come
first, and more clicks go through the rest. A game in full screen minimises itself
when you leave its workspace; it is brought back up when you return, unless it was
down before you left. Needs Windows 11 24H2 or newer: switching isn't a public part
of Windows, so a big Windows update can break it, and then the numbers disappear.

## Windows of other programs

Borders, corners and title bars follow the theme (Settings > General has a
switch for each). Programs that draw their own top bar, such as most browsers
and chat apps, don't show the title bar colours.

Right-click an app on the bar for **Opacity**: it makes all of that app's
windows see-through, text and pictures included, from 100% down to 30%. A window
that fills the whole screen is solid meanwhile. Programs that run as
administrator or are see-through by themselves can't be changed. It is kept in
`config.json` under `windows`, `app_opacity`.

Settings > Windows > **Opacity when not focused or under the mouse** fades the
windows you aren't using; the slider's end is off. They come back when you click
them or rest the mouse on them. An app with an opacity of its own fades from
there. Full screen windows never fade, and "Fade when not in use" in the menu of
an app on the bar leaves that app out, for a video next to your work. Kept as
`unused_opacity` and `never_fade`.

All of it is taken back when the shell quits, and by a small second process if
it crashes.

## App icons

Settings > Look > **App icons** picks the style for the bar and the menu.
"Icon's own colour" draws each icon in shades of one colour, the main one of the icon
itself, made brighter or darker only as far as it takes to be seen. "Lines, own
colour" does that with symbols. "Lines"
shows a simple symbol for each app instead of its icon: a globe for browsers, a
gamepad for Steam. "Lines, colours" gives each one of the theme's colours, close
to the app's own where possible and spread so that few look the same. An app without a symbol shows its logo in one colour.

Right-click an app on the bar > **Symbol** to pick another one, or its logo. Type
to search. Kept in `config.json` under `bar`, `app_symbols`. The list, and which
apps get what by themselves, is in `kit/src/symbols.rs` in `common`.

White parts of icons are see-through, so the bar shows there. Icons that are mostly
white stay whole, and in the original style so do those of which only black would be left
(on a dark theme). Settings > Look > **See-through white in icons** turns that off.
Satchel keeps the white, because most document icons are white pages.

## Default apps

Settings > Default apps: terminal, browser, code and text, AI agent, files, music,
mail and chat. Keybinds and the menu open these, and Satchel uses the terminal
and the editor. "Automatic" takes Satchel for files, Script as terminal, Grimoire for code, Windows'
own choice for the browser, and otherwise the first well-known app that is
installed. What Windows opens files and links with is a setting of Windows, and
the last row leads there.

## Clear glass

Look > Background blur > glass. Everything behind a panel melts into soft
colours under a dark tint, and a hairline catches light at the top left corner
(a border of 0 turns it off; its width doesn't matter on glass). Windows can't
blur this way by itself, so the shell reads the screen behind its own panels
and draws it. Nothing is
stored or sent. The opacity setting is the tint of the glass; over a bright
background it gets stronger by itself, so text stays readable. The shell looks
behind its panels with the magnifier that is part of Windows (`kit/src/magnify.rs` in `common`),
so they don't flicker in screen sharing and recordings. Large windows
(Satchel, Grimoire) use Windows' soft blur under the same tint, edge light and
row colours; Satchel's menus are real glass. That blur fails where a window hangs over the
screen's edges, so both stay inside the screen when maximised.

Windows paints a window's border colour as a sheet behind see-through windows.
A program that draws its own edge can set the window property `SanctumOwnEdge`
to 1, and the shell leaves its border alone.

## The bar's layout

Settings > Bar has the switches: pinned (off = hidden until the mouse stays at the
edge of the screen; `"auto_hide"` in the file), how long it has to stay there
(0 to 1 second; `"open_delay"` in milliseconds), processor, memory,
graphics card and network meters, window title, size, position. The Arrange tab moves every part without dragging and has three layouts to start from.

In `config.json` the layout is one list. `|` is where a section ends:

    "layout": ["menu", "apps", "|", "space", "|", "clock", "power"]

`apps-1` to `apps-8` are extra sections of apps, and `"app_sections"` says which
app is in which. A section with nothing to show has no box.

`space` takes all free room and `gap` is a small one. Alone between two `|`
they are room between sections, next to other parts they are room inside one.
Two `space`s put what is between them in the middle of the screen.
"position" is the side of the screen: "bottom" (also when left out), "top",
"left" or "right". On an upright bar "left" and "right" below mean top and bottom.
"backdrop" is what is behind the sections: "bar" is one background from end to
end, "sections" draws only the sections, and "auto" takes the first while the
bar is pinned and the second while it hides. "justify" lines up all sections:
"left", "middle", "right", "spread", or "spaces" to go by the spaces above. To
place one section, right click it and change "This section", or drop it in the
middle of the free room.

## Theme

Apps read `~/.config/theme/current.json`. The themes themselves are in
`~/.config/theme/themes/`. Save a change there and everything follows.

    colors      background, foreground, accent, accent2 and accent3 (optional), cursor,
                selection, ansi (16)
    shape       radius, border, gap (pixels)
    background  opacity (0 to 1; bar and menus), window_opacity (Satchel,
                Script and Grimoire; the same when left out),
                unfocused_opacity (those without the keyboard), blur (none, soft, strong, glass)
    icons       style (palette, accent, own, original, lines, color lines,
                own lines), strength (0 to 1),
                tint (optional, normally the accent)
    font        family, size

There are three accents. The primary one (accent) does most of the work,
everything on the bar included. The secondary (accent2) is for headings, chosen
values and the tab in front, the tertiary (accent3) for details: the artist of a
song, keys you changed, disk space, the frame for selecting files. Left out,
they are picked from the other colours of the theme. For a theme with a single
accent set them to the same colour; in the editor "Same as the primary" does
that, and they then change along with it.

Settings > Themes: the pencil on a theme uses it and opens its editor. Every
colour has a page with sliders for colour, strength and brightness, the other
colours of the theme to pick from, and the line at the top takes a code (Ctrl+V
works): #b48cff, #fff or 180 140 255. Shape, glass, font, icons and the name are
there too. Changes show everywhere at once and are saved as you go; "Undo all
changes" goes back to how the theme was when you opened the editor, and themes
that came with Sanctum have "Back to its first colours". To keep the original,
copy the theme first.

Sections other apps add are kept. Omarchy themes work too: put a folder with
its `colors.toml` in `~/.config/omarchy/themes/`.

Rust apps can use the `theme` library in the `common` repository.

## Settings

`~/.config/sanctum/config.json`, or the menu. "Theme Explorer and Windows
colours" changes light/dark mode and the accent colour for all of Windows. The
old values are saved in `windows-backup.json` first and return when it's off.
