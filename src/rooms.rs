//! Genres, radio and settings.
use crate::{together::{LATE, late, snap}, api::Station, app::*, color::alpha, discord::{self, Link}, eq, motion::*, overlay::{Dialog, Thing}, store::{Level, Tone}, update::{State, VERSION}, widgets::*};
use egui::*;

/// The keyboard, as shown in settings.
macro_rules! keys { ($c:literal) => { [("Space", "Play or pause"), (concat!($c, " and left or right"), "Previous or next song"), ("Left or right", "Back or forward 5 seconds"), (concat!($c, " and up or down"), "Volume"), ("F", "Player view"), ("W", "Lyrics"), ("Q", "Queue"), ("L", "Add to favourites"), ("S", "Shuffle"), ("R", "Repeat"), ("M", "Mute"), (concat!($c, " K"), "Search"), ("T", "Listen together"), (concat!($c, " comma"), "Settings")] } }
const KEYS: [(&str, &str); 14] = if cfg!(target_os = "macos") { keys!("Cmd") } else { keys!("Ctrl") };

impl App {
    /// A page's name in large type, with a count beside it.
    pub fn heading(&mut self, ui: &Ui, v: &View, sy: f32, s: &str, more: &str) -> Rect {
        let e = self.m.enter(v.since, 0); let th = self.th; let r = text(&v.p, pos2(v.r.left() - 2.0, 52.0 - sy), Align2::LEFT_TOP, s, 66.0, 880.0, alpha(th.text, e)); if !more.is_empty() { text(&v.p, pos2(r.right() + 18.0, r.bottom() - 14.0), Align2::LEFT_BOTTOM, more, 15.0, 430.0, alpha(th.text2, e)); } if !v.old { say(ui, Id::unique("page-title"), r, Role::Heading, &if more.is_empty() { s.to_owned() } else { format!("{s}, {more}") }) } r
    }

    // ---- genres: a wall of keys, wider the more music they hold ----------------------------------
    pub fn genres(&mut self, ui: &mut Ui, v: &View) {
        let gs = self.lib.genres.clone(); let th = self.th; let (gap, tall, y0) = (22.0, 148.0, 166.0); let mid = gs.get(gs.len() / 2).map_or(1.0, |g| g.songs.max(1) as f32); let wide = v.r.width(); let size = |n: u32| (17.0 + 9.0 * (1.0 + n as f32 / mid).log2()).clamp(20.0, 40.0);
        // A key is as wide as its name needs, and names grow with the music behind them.
        let want: Vec<f32> = gs.iter().map(|g| (layout(&v.p, &g.name, size(g.songs), 820.0, th.text, 340.0, 1).size().x + tall - 40.0 + 74.0).max(210.0)).collect();
        // Fill each row, then stretch it to the edges.
        let mut rows: Vec<(usize, usize, f32)> = vec![]; let (mut from, mut sum) = (0, 0.0); for (i, w) in want.iter().copied().enumerate() { if i > from && sum + w + gap * (i - from) as f32 > wide { rows.push((from, i, (wide - gap * (i - from - 1) as f32) / sum)); from = i; sum = 0.0 } sum += w } if from < gs.len() { rows.push((from, gs.len(), ((wide - gap * (gs.len() - from - 1) as f32) / sum).min(1.25))) }
        let sy = self.scroll(ui, &Page::Genres, v.r, y0 + rows.len() as f32 * (tall + gap) + 130.0, v.live); self.heading(ui, v, sy, "Genres", &count(gs.len(), "genre"));
        if gs.is_empty() { text(&v.p, pos2(v.r.left(), y0 + 20.0), Align2::LEFT_TOP, "No genres yet", 34.0, 820.0, th.text); text(&v.p, pos2(v.r.left(), y0 + 68.0), Align2::LEFT_TOP, "They come from the genre tags in your music files. Once those are there, so are these.", 16.0, 430.0, th.text2); }
        let (a0, a1) = (((sy - y0) / (tall + gap)).floor().max(0.0) as usize, (((sy + self.win.height() - y0) / (tall + gap)).ceil().max(0.0) as usize + 1).min(rows.len()));
        for (n, &(a, b, k)) in rows.iter().enumerate().take(a1).skip(a0.saturating_sub(1)) { let mut x = v.r.left(); for (i, g) in gs[a..b].iter().enumerate() {
            let w = want[a + i] * k; let e = self.m.enter(v.since, n * 2 + i); let r = Rect::from_min_size(pos2(x, y0 + n as f32 * (tall + gap) - sy + (1.0 - e) * 30.0), vec2(w, tall)); x += w + gap; let id = Id::unique(("genre", &g.name)); let page = Page::Genre(g.name.clone()); let h = hit(ui, id, r, v.live); tag(ui, id, Role::Button, &format!("{}, {}", g.name, count(g.songs as usize, "song"))); self.reveal(&Page::Genres, &h, r); let o = self.m.flag(id, h.over || h.focus, FLOW).max(0.0); let lv = level(&mut self.m, id, &h, 0.72, false); let mut p = v.p.clone(); p.multiply_opacity(e);
            mould(&p, &th, r, 30.0, lv, 8.0); if h.focus { ring(&p, &th, r, 30.0) } let s = tall - 40.0; let c = Rect::from_center_size(pos2(r.right() - 20.0 - s * 0.5, r.center().y), Vec2::splat(s * (1.0 + 0.05 * o))); let art = self.lib.genre_art.get(&g.name).cloned(); if let Some(art) = &art && w > s + 110.0 { cast(&p, &th, c, 16.0, 0.07 * o, 5.0, e); self.cover(&p, art, Slab { rect: c, radius: 16.0, rot: 0.07 * o, tilt: Vec2::ZERO }, self.fine(s * 1.05), e) }
            let room = w - 44.0 - if art.is_some() && w > s + 110.0 { s + 14.0 } else { 0.0 }; let t = layout(&p, &g.name, size(g.songs), 820.0, th.text, room.max(60.0), 1); p.galley(pos2(r.left() + 22.0, r.bottom() - 42.0 - t.size().y), t, th.text); text(&p, pos2(r.left() + 23.0, r.bottom() - 36.0), Align2::LEFT_TOP, &count(g.songs as usize, "song"), 14.0, 430.0, th.text2);
            if h.alt { self.open_menu(h.at.filter(|_| h.over).unwrap_or(r.center()), Thing::Genre(g.clone())) } if h.click { self.go(page, None) }
        } }
    }
    /// Play, shuffle and more, for any page that holds songs.
    pub fn play_row(&mut self, ui: &Ui, v: &View, id: Id, at: Pos2, page: Page, more: Option<Thing>) -> f32 {
        let th = self.th; let (h, r) = pill_btn(ui, &v.p, &mut self.m, &th, id.with("p"), at, ic::PLAY, "Play", true, v.live); // In a narrow window Shuffle is only in the menu, where it always is as well.
        let tight = self.win.width() < 1210.0 && more.is_some() && !matches!(page, Page::Genre(_)); let (s, r) = if tight { (Hit::default(), r) } else { pill_btn(ui, &v.p, &mut self.m, &th, id.with("s"), pos2(r.right() + 12.0, at.y), ic::SHUFFLE, "Shuffle", false, v.live) }; if h.click || s.click { let mix = s.click; if !mix { self.shuffle = false } self.play_page(page, mix) }
        let mut x = r.right() + 12.0; if let Some(t) = more { let c = pos2(x + 24.0, at.y + 24.0); if round_btn(ui, &v.p, &mut self.m, &th, id.with("m"), "More", c, 48.0, ic::DOTS_THREE, 22.0, th.text, 0.86, None, v.live).click { self.open_menu(c + vec2(-24.0, 32.0), t) } x += 60.0 } x
    }

    // ---- radio -------------------------------------------------------------------------------------
    pub fn radio(&mut self, ui: &mut Ui, v: &View) {
        let items = self.lib.stations.clone(); let th = self.th; let (rh, y0) = (92.0, 170.0); let sy = self.scroll(ui, &Page::Radio, v.r, y0 + items.len() as f32 * rh + 140.0, v.live); self.heading(ui, v, sy, "Radio", &if items.is_empty() { String::new() } else { count(items.len(), "station") });
        let w = pill_w(&v.p, ic::PLUS, "Add station", 48.0); if pill_btn(ui, &v.p, &mut self.m, &th, Id::unique("station-add"), pos2(v.r.right() - w, 68.0 - sy), ic::PLUS, "Add station", items.is_empty(), v.live).0.click { self.open_sheet(Dialog::Station(Station::default()), String::new(), String::new()) }
        if items.is_empty() && self.lib.stations_in { text(&v.p, pos2(v.r.left(), y0 + 20.0), Align2::LEFT_TOP, "No stations yet", 34.0, 820.0, th.text); text(&v.p, pos2(v.r.left(), y0 + 68.0), Align2::LEFT_TOP, "Got a favourite station? Add its stream address and I'll save it on your server.", 16.0, 430.0, th.text2); }
        for (i, s) in items.iter().enumerate() {
            let r = Rect::from_min_size(pos2(v.r.left() - 12.0, y0 + i as f32 * rh - sy), vec2(v.r.width() + 24.0, rh)); if r.bottom() < -rh || r.top() > self.win.bottom() + rh { continue } let id = Id::unique(("station", &s.id)); let e = self.m.enter(v.since, i); let h = hit(ui, id, r, v.live); let on = self.song().is_some_and(|x| x.id == format!("radio-{}", s.id)); let air = self.on_air.as_ref().filter(|o| on && !o.1.is_empty()).map(|o| o.1.clone());
            tag_on(ui, id, Role::Button, &format!("{}{}", s.name, air.as_ref().map_or(String::new(), |a| format!(", {a}"))), on && self.playing); self.reveal(&Page::Radio, &h, r); let mut p = v.p.clone(); p.multiply_opacity(e); let plate = r.shrink2(vec2(0.0, 5.0)); let lv = level(&mut self.m, id, &h, 0.0, on); mould(&p, &th, plate, 28.0, lv, 6.0); if h.focus { ring(&p, &th, plate, 28.0) }
            let c = pos2(r.left() + 52.0, r.center().y); mould(&p, &th, Rect::from_center_size(c, Vec2::splat(52.0)), 26.0, if on { 1.0 } else { -0.8 }, 4.0); if on { self.bars(&p, c, th.mark) } else { icon(&p, c, ic::RADIO, 23.0, th.text2) } let o = self.m.flag(id.with("t"), h.over || on, SNAP); let host = s.url.split("://").last().unwrap_or("").split(['/', '?']).next().unwrap_or("").to_owned();
            text_in(&p, pos2(r.left() + 98.0, r.center().y - 12.0), Align2::LEFT_CENTER, &s.name, 27.0, 620.0 + 200.0 * o.clamp(0.0, 1.0), if on { th.mark } else { th.text }, r.width() - 190.0); text_in(&p, pos2(r.left() + 99.0, r.center().y + 17.0), Align2::LEFT_CENTER, &air.unwrap_or(host), 14.5, 430.0, th.text2, r.width() - 190.0);
            let d = pos2(r.right() - 44.0, r.center().y); if round_btn(ui, &p, &mut self.m, &th, id.with("d"), &format!("More for {}", s.name), d, 40.0, ic::DOTS_THREE, 20.0, th.text2, 0.0, None, v.live).click { self.open_menu(d + vec2(-242.0, 26.0), Thing::Station(s.clone())) } if h.alt { self.open_menu(h.at.filter(|_| h.over).unwrap_or(r.center()), Thing::Station(s.clone())) } if h.click { self.tune_to(s) }
        }
    }

    // ---- settings ----------------------------------------------------------------------------------
    pub fn settings(&mut self, ui: &mut Ui, v: &View) {
        let hid = Id::unique("settings-h"); let hgt = self.m.peek_rect(hid).map_or(1600.0, |r| r.height()); let sy = self.scroll(ui, &Page::Settings, v.r, hgt, v.live); let th = self.th; self.heading(ui, v, sy, "Settings", ""); let x1 = v.r.left() + v.r.width().min(900.0); let mut y = 176.0 - sy; let live = v.live;

        reached(); self.section(ui, v, &mut y, "Appearance");
        let r = self.setting(ui, v, &mut y, "Theme", "", x1); if let (Some(i), _) = segmented(ui, &v.p, &mut self.m, &th, Id::unique("set-tone"), r.right_center() - vec2(0.0, 22.0), &["Light", "Dark", "Match system"], match self.cfg.tone { Tone::Light => 0, Tone::Dark => 1, Tone::System => 2 }, live) { self.cfg.tone = [Tone::Light, Tone::Dark, Tone::System][i]; self.cfg.save() }
        let r = self.setting(ui, v, &mut y, "Less motion", "Keeps everything calm. Things change in place instead of moving and drifting.", x1); if self.toggle_at(ui, v, "Less motion", r, self.cfg.reduce) { self.cfg.reduce = !self.cfg.reduce; self.m.reduce = self.cfg.reduce; self.cfg.save() }
        if self.tray.can() {
            let (name, note) = if cfg!(target_os = "macos") { ("Keep playing when closed", "Close the window and I'll keep the music playing from the menu bar and the Dock. Turn this off to quit instead.") } else { ("Close to the tray", "Close the window and I'll keep the music playing from beside the clock. Turn this off to quit instead.") };
            let r = self.setting(ui, v, &mut y, name, note, x1); if self.toggle_at(ui, v, name, r, self.cfg.tray) { self.cfg.tray = !self.cfg.tray; self.tray.show(self.cfg.tray); self.cfg.save() }
            if cfg!(target_os = "macos") { let name = "Player on the lock screen"; let r = self.setting(ui, v, &mut y, name, "Lock your Mac while music plays and I'll be there too, so you can pause or skip without your password.", x1); if self.toggle_at(ui, v, name, r, self.cfg.lock) { self.cfg.lock = !self.cfg.lock; self.tray.lock(self.cfg.lock); self.cfg.save() } }
        } else if cfg!(target_os = "linux") && self.media.door() {
            // GNOME has no tray of its own, so this has to be asked for: the music would go on with nothing on screen.
            let name = "Keep playing when closed"; let r = self.setting(ui, v, &mut y, name, "This desktop has no tray for my icon. Open Nyckel again and I'm back, or use the desktop's media controls.", x1); if self.toggle_at(ui, v, name, r, self.cfg.linger) { self.cfg.linger = !self.cfg.linger; self.cfg.save() }
        }
        if crate::launch::appimage().is_some() { let r = self.setting(ui, v, &mut y, "Show in the app launcher", "Puts me next to your other apps, and follows this file if you move it.", x1); if self.toggle_at(ui, v, "Show in the app launcher", r, self.cfg.listed) { self.cfg.listed = !self.cfg.listed; crate::launch::keep(self.cfg.listed); self.cfg.save() } }

        self.section(ui, v, &mut y, "Sound");
        let r = self.setting(ui, v, &mut y, "Smart DJ", "When your queue runs out, I'll keep the music going with songs from your library that go well with what you just heard. I never download anything for it.", x1); if self.toggle_at(ui, v, "Smart DJ", r, self.cfg.dj) { self.set_dj(!self.cfg.dj) }
        let r = self.setting(ui, v, &mut y, "Crossfade", "Lets one song melt into the next. Songs that follow each other on an album stay gapless.", x1); let f = self.cfg.fade; let said = if f < 0.5 { "Off".to_owned() } else { format!("{f:.0} seconds") }; if let Some(n) = self.slide_at(ui, v, "Crossfade", &said, r, f / 12.0) { self.cfg.fade = (n * 12.0).round(); self.tune() }
        let r = self.setting(ui, v, &mut y, "Even out loudness", "No more reaching for the volume. Uses the ReplayGain values in your files; files without them play as they are.", x1); if let (Some(i), _) = segmented(ui, &v.p, &mut self.m, &th, Id::unique("set-level"), r.right_center() - vec2(0.0, 22.0), &["Off", "By song", "By album"], self.cfg.level as usize, live) { self.cfg.level = [Level::Off, Level::Song, Level::Album][i]; self.tune(); self.cfg.save() }
        let rates = [0, 320, 192, 128]; let r = self.setting(ui, v, &mut y, "Streaming quality", "On a slow or limited connection? Lower settings use less data. The server converts the songs, starting with the next one.", x1); if let (Some(i), _) = segmented(ui, &v.p, &mut self.m, &th, Id::unique("set-rate"), r.right_center() - vec2(0.0, 22.0), &["Original", "320", "192", "128"], rates.iter().position(|k| *k == self.cfg.kbps).unwrap_or(0), live) { self.cfg.kbps = rates[i]; self.tune(); self.cfg.save() }
        self.equalizer(ui, v, &mut y, x1);

        self.section(ui, v, &mut y, "Lyrics");
        let r = self.setting(ui, v, &mut y, "Look up lyrics online", "Finds the words when your server doesn't have them, so you can sing along. lrclib.net sees the artist, title, album and length of the songs you play.", x1); if self.toggle_at(ui, v, "Look up lyrics online", r, self.cfg.online) { let on = !self.cfg.online; self.go_online(on) }
        let r = self.setting(ui, v, &mut y, "Translations", "Shows a translation or pronunciation under each line when the lyrics come with one.", x1); if self.toggle_at(ui, v, "Translations", r, self.cfg.gloss) { self.cfg.gloss = !self.cfg.gloss; self.cfg.save() }
        let r = self.setting(ui, v, &mut y, "Timing", "Wireless speakers play a little late. If the words run ahead of the music, move the slider left until it feels right.", x1); let n = self.cfg.nudge; let said = if n.abs() < 0.03 { "In time".to_owned() } else { format!("{:.2} seconds {}", n.abs(), if n > 0.0 { "earlier" } else { "later" }) }; if let Some(k) = self.slide_at(ui, v, "Lyrics timing", &said, r, n / 2.0 + 0.5) { self.cfg.nudge = ((k - 0.5) * 2.0 / 0.05).round() * 0.05 }

        self.section(ui, v, &mut y, "Listening together");
        let r = self.setting(ui, v, &mut y, "Direct connections", "People on your Navidrome need nothing else to listen along with you. This lets in those who aren't on it, if they have your invitation and the songs. You both see each other's internet address, and the public servers of iroh.computer help you find each other. They can't read what is said, and no music goes that way.", x1); if self.toggle_at(ui, v, "Direct connections", r, self.cfg.direct) { self.cfg.direct = !self.cfg.direct; self.cfg.save() }
        let r = self.setting(ui, v, &mut y, "Speaker delay", LATE, x1); if let Some(k) = self.slide_at(ui, v, "Speaker delay", &late(self.cfg.lag), r, self.cfg.lag + 0.5) { self.cfg.lag = snap(k) }

        if discord::known() {
            self.section(ui, v, &mut y, "Discord"); let name = "Show what you're playing";
            let r = self.setting(ui, v, &mut y, name, "Show your friends what you're listening to: the song, artist, album, cover and progress. Nyckel collects nothing, and who sees it is between you and Discord. Covers come from MusicBrainz and its sister sites ListenBrainz and Cover Art Archive, which see the artist, album and song.", x1); if self.toggle_at(ui, v, name, r, self.cfg.discord) { self.cfg.discord = !self.cfg.discord; self.cfg.save() }
            let (s, note) = match self.discord.link() { Link::Off => (String::new(), String::new()), Link::Open(who) => (if who.is_empty() { "Connected to Discord :)".into() } else { format!("Connected to Discord as {who} :)") }, "Who can see it is up to the activity settings in Discord.".into()), Link::Closed => ("Discord isn't open".into(), "No hurry. I'll connect as soon as the Discord app is running on this computer.".into()), Link::Refused => ("Discord turned me away".into(), "I'll try again in a few minutes. It may take a newer version of me.".into()),
                Link::Relay => ("Connected to arRPC, not to Discord itself".into(), "arRPC passes songs on to apps such as Vesktop. If nothing shows up there, turn on Rich Presence in that app's settings and make sure arRPC runs only once.".into()), Link::Unliked(why) => ("Discord doesn't show this song".into(), if why.is_empty() { "It didn't say why. I'll try again with the next one.".into() } else { format!("Discord says: {why}") }) };
            if !s.is_empty() { self.setting(ui, v, &mut y, &s, &note, x1); }
        }

        self.section(ui, v, &mut y, "Your year in music");
        let r = self.setting(ui, v, &mut y, "Listening notes", "I write down what you play and when, on this computer only. Your year in music is made from these notes and from the play counts on your server.", x1); if self.toggle_at(ui, v, "Listening notes", r, self.cfg.diary) { self.cfg.diary = !self.cfg.diary; self.cfg.save(); self.date() }
        let mut x = v.r.left(); for year in self.years.clone() { let (h, r) = pill_btn(ui, &v.p, &mut self.m, &th, Id::unique(("set-year", year)), pos2(x, y + 6.0), "", &format!("Look back on {year}"), false, live); x = r.right() + 14.0; if h.click { self.look_back(year) } }
        if pill_btn(ui, &v.p, &mut self.m, &th, Id::unique("set-forget"), pos2(x, y + 6.0), ic::TRASH, "Delete the notes", false, live).0.click { self.open_sheet(Dialog::Forget, String::new(), String::new()) } y += 70.0;

        self.section(ui, v, &mut y, "Accounts"); let servers = self.cfg.servers.clone();
        for (i, s) in servers.iter().enumerate() {
            let on = i == self.cfg.active; let r = Rect::from_min_max(pos2(v.r.left() - 14.0, y + 4.0), pos2(x1 + 14.0, y + 80.0)); y += 88.0; let id = Id::unique(("account", &s.base, &s.user)); let h = hit(ui, id, r, live && !on); if on { say(ui, id.with("now"), r.with_max_x(r.right() - 160.0), Role::Label, &format!("Signed in to {} as {}", s.host(), s.user)) } else { tag(ui, id, Role::Button, &format!("Switch to {} on {}", s.user, s.host())) } let lv = level(&mut self.m, id, &h, 0.0, on); mould(&v.p, &th, r, 24.0, lv, 5.0); if h.focus { ring(&v.p, &th, r, 24.0) }
            icon(&v.p, r.left_center() + vec2(40.0, 0.0), ic::HARD_DRIVES, 24.0, if on { th.mark } else { th.text2 }); text_in(&v.p, r.left_center() + vec2(74.0, -10.0), Align2::LEFT_CENTER, s.host(), 17.0, 620.0, th.text, r.width() - 260.0); let kind = if s.kind == crate::api::Kind::Jellyfin { "Jellyfin" } else { "Navidrome or Subsonic" }; text_in(&v.p, r.left_center() + vec2(74.0, 12.0), Align2::LEFT_CENTER, &format!("{}, {kind}", s.user), 14.0, 430.0, th.text2, r.width() - 260.0);
            let w = pill_w(&v.p, "", "Sign out", 40.0); if big_pill(ui, &v.p, &mut self.m, &th, id.with("out"), pos2(r.right() - 20.0 - w, r.center().y - 20.0), "", "Sign out", 40.0, false, live).0.click { self.open_sheet(Dialog::Leave(i), String::new(), String::new()) } if h.click { return self.switch(i) }
        }
        if pill_btn(ui, &v.p, &mut self.m, &th, Id::unique("account-add"), pos2(v.r.left(), y + 12.0), ic::PLUS, "Add another server", false, live).0.click { self.add_server() } y += 76.0;

        self.updates(ui, v, &mut y, x1);
        if pill_btn(ui, &v.p, &mut self.m, &th, Id::unique("settings-whats-new"), pos2(v.r.left(), y), "", "What's new", false, live).0.click {
            self.open_sheet(Dialog::WhatsNew, String::new(), String::new());
        }
        y += 64.0;

        self.section(ui, v, &mut y, "Keyboard"); let half = KEYS.len() / 2; let w = (x1 - v.r.left() - 40.0) * 0.5;
        for (i, (k, what)) in KEYS.iter().enumerate() { let at = pos2(v.r.left() + (i / half) as f32 * (w + 40.0), y + 26.0 + (i % half) as f32 * 46.0); let g = layout(&v.p, k, 13.5, 620.0, th.text, 220.0, 1); let b = Rect::from_min_size(at - vec2(0.0, 17.0), g.size() + vec2(24.0, 0.0)).with_max_y(at.y + 17.0); mould(&v.p, &th, b, 12.0, 0.8, 3.0); v.p.galley(b.center() - g.size() * 0.5, g, th.text); text(&v.p, pos2(b.right() + 14.0, at.y), Align2::LEFT_CENTER, what, 15.0, 430.0, th.text2); say(ui, Id::unique(("keys", i)), b.with_max_x(b.right() + 160.0), Role::Label, &format!("{k}: {what}")) }
        if let Some(r) = reached() { self.reveal(&Page::Settings, &Hit { gained: true, ..Default::default() }, r) }
        y += half as f32 * 46.0; self.m.put_rect(hid, Rect::from_min_size(Pos2::ZERO, vec2(1.0, y + sy + 150.0)));
    }
    /// Which version this is, and whether it looks for the next one.
    fn updates(&mut self, ui: &Ui, v: &View, y: &mut f32, x1: f32) {
        self.section(ui, v, y, "Updates"); let th = self.th; let name = format!("Nyckel {VERSION}"); let Some(u) = &self.up else { self.setting(ui, v, y, &name, "You built this copy yourself, nice :) New versions come from where you got the source.", x1); return };
        let (s, quiet, by_hand) = (u.state(), u.quiet(), u.by_hand()); let (note, go) = match &s {
            State::Looking => ("Having a look for something new.".to_owned(), ""), State::Current => ("You have the newest version. All good :)".into(), "Check now"), State::Fetching(n) => (format!("Getting {n} for you. The music keeps playing."), ""), State::Ready(n) => (format!("{n} is ready and opens the next time you start Nyckel."), "Restart"),
            State::Offer(n) if by_hand => (format!("{n} is out. I can't swap this copy myself, so please download the new one."), "Get it"), State::Offer(n) => (format!("{n} is out, whenever you're ready."), "Update"), State::Failed(None, e) => (format!("I couldn't look for a new version. {e}"), "Try again"), State::Failed(Some(n), e) => (format!("{n} didn't want to install. {e}"), "Get it"), State::Idle | State::Updated => ("".into(), "Check now"),
        };
        let r = self.setting(ui, v, y, &name, &note, x1); if !go.is_empty() { let w = pill_w(&v.p, "", go, 42.0); let solid = matches!(s, State::Ready(_) | State::Offer(_)); if big_pill(ui, &v.p, &mut self.m, &th, Id::unique("update-go"), pos2(r.right() - w, r.center().y - 21.0), "", go, 42.0, solid, v.live).0.click { let u = self.up.as_ref().unwrap(); match &s { State::Ready(_) => self.restart(), State::Offer(n) if !by_hand => u.install(n.clone()), State::Offer(n) | State::Failed(Some(n), _) => crate::update::browse(&crate::update::page(Some(n))), _ => u.look() } } }
        let (name, does) = if quiet { ("Update automatically", "When I start, I ask GitHub for a new version and install it quietly in the background.") } else { ("Look for updates", "When I start, I ask GitHub for a new version and tell you about it.") };
        let r = self.setting(ui, v, y, name, &format!("{does} GitHub sees your internet address and which version you have, but nothing about your music."), x1); if self.toggle_at(ui, v, name, r, self.cfg.fresh) { self.cfg.fresh = !self.cfg.fresh; self.up.as_ref().unwrap().auto(self.cfg.fresh); self.cfg.save() }
    }
    /// The equalizer: a switch, ready-made curves, and ten faders with the resulting curve drawn behind them.
    fn equalizer(&mut self, ui: &Ui, v: &View, y: &mut f32, x1: f32) {
        let th = self.th; let r = self.setting(ui, v, y, "Equalizer", "Make it sound the way you like it. Boosting one part turns the rest down a little, so nothing distorts.", x1); if self.toggle_at(ui, v, "Equalizer", r, self.cfg.eq_on) { self.cfg.eq_on = !self.cfg.eq_on; self.tune(); self.cfg.save() }
        let open = self.m.flag(Id::unique("eq-open"), self.cfg.eq_on, FLOW).clamp(0.0, 1.0); let (top, tall) = (*y + 10.0, 344.0); *y += tall * open; if open < 0.02 { return } let live = v.live && open > 0.9; let mut p = v.p.with_clip_rect(v.p.clip_rect().intersect(Rect::everything_above(top - 10.0 + tall * open))); p.multiply_opacity(smooth(0.1, 0.8, open));
        let set = self.cfg.eq; let mut names: Vec<&str> = eq::PRESETS.iter().map(|x| x.0).collect(); names.push("Custom"); let sel = eq::PRESETS.iter().position(|x| x.1 == set).unwrap_or(eq::PRESETS.len());
        if let (Some(i), _) = segmented(ui, &p, &mut self.m, &th, Id::unique("eq-set"), pos2(x1, top), &names, sel, live) && i != sel { self.cfg.eq = eq::PRESETS.get(i).map_or(self.cfg.own, |x| x.1); self.tune(); self.cfg.save() }
        let (a, b) = (v.r.left() + 78.0, x1 - 30.0); let (t0, t1) = (top + 96.0, top + 266.0); let col = |i: f32| mix(a, b, i / (eq::N - 1) as f32); let high = |db: f32| mix((t0 + t1) * 0.5, t0, db / eq::MOST);
        for (s, db) in [("+12 dB", eq::MOST), ("0", 0.0), ("-12 dB", -eq::MOST)] { text(&p, pos2(v.r.left(), high(db)), Align2::LEFT_CENTER, s, 13.0, 460.0, th.text2); }
        // The curve the sound really gets, drawn from the filters themselves.
        let shown: eq::Gains = std::array::from_fn(|i| self.m.peek(Id::unique(("eq", i)).with("v")).unwrap_or(set[i])); let c = eq::Curve::new(48000, &shown); let line: Vec<Pos2> = (0..=180).map(|k| { let i = -0.35 + k as f32 / 180.0 * 9.7; pos2(col(i), high((c.db((eq::HZ[0] * i.exp2()) as f64) as f32).clamp(-eq::MOST * 1.12, eq::MOST * 1.12))) }).collect(); p.add(Shape::line(line, Stroke::new(3.0, alpha(th.live, 0.5))));
        for i in 0..eq::N {
            let x = col(i as f32); let id = Id::unique(("eq", i)); let hz = if eq::HZ[i] < 1000.0 { format!("{} hertz", eq::NAMES[i]) } else { format!("{} kilohertz", eq::HZ[i] / 1000.0) }; let (to, end, _) = fader(ui, &p, &mut self.m, &th, id, &hz, Rect::from_x_y_ranges(x - 1.0..=x + 1.0, t0..=t1), set[i], eq::MOST, live);
            if let Some(db) = to && db != self.cfg.eq[i] { self.cfg.eq[i] = db; self.cfg.own = self.cfg.eq; self.tune() } if end { self.cfg.save() }
            let g = self.cfg.eq[i]; let said = if g == 0.0 { "0".to_owned() } else if g.fract() == 0.0 { format!("{g:+.0}") } else { format!("{g:+.1}") }; text(&p, pos2(x, t0 - 26.0), Align2::CENTER_CENTER, &said, 14.0, 600.0, if g == 0.0 { th.text2 } else { th.mark }); text(&p, pos2(x, t1 + 28.0), Align2::CENTER_CENTER, &format!("{}{}", eq::NAMES[i], if i == 0 { " Hz" } else { "" }), 14.0, 500.0, th.text2);
        }
    }
    fn section(&mut self, ui: &Ui, v: &View, y: &mut f32, s: &str) { *y += 26.0; let r = text(&v.p, pos2(v.r.left(), *y), Align2::LEFT_TOP, s, 27.0, 820.0, self.th.text); say(ui, Id::unique(("section", s)), r, Role::Heading, s); *y += 50.0 }
    /// One setting: its name and what it does on the left, and the space for its control on the right.
    fn setting(&mut self, ui: &Ui, v: &View, y: &mut f32, name: &str, note: &str, x1: f32) -> Rect {
        let th = self.th; let g = layout(&v.p, note, 14.5, 430.0, th.text2, (x1 - v.r.left() - 340.0).max(220.0), 7); let h = if note.is_empty() { 60.0 } else { g.size().y + 46.0 }; let r = Rect::from_min_max(pos2(v.r.left(), *y), pos2(x1, *y + h)); text(&v.p, pos2(r.left(), if note.is_empty() { r.center().y } else { r.top() + 20.0 }), Align2::LEFT_CENTER, name, 16.5, 580.0, th.text); if !note.is_empty() { let b = Rect::from_min_size(pos2(r.left(), r.top() + 34.0), g.size()); v.p.galley(b.min, g, th.text2); say(ui, Id::unique(("note", name)), b, Role::Label, note) } *y += h + 12.0; r
    }
    fn toggle_at(&mut self, ui: &Ui, v: &View, name: &str, r: Rect, on: bool) -> bool { let th = self.th; let b = Rect::from_center_size(pos2(r.right() - 32.0, r.center().y), vec2(64.0, 36.0)); switch(ui, &v.p, &mut self.m, &th, Id::unique(("switch", name)), name, b, on, v.live) }
    /// A slider with its value spelled out above it. Saves when let go.
    fn slide_at(&mut self, ui: &Ui, v: &View, name: &str, said: &str, r: Rect, k: f32) -> Option<f32> { let th = self.th; let b = Rect::from_center_size(pos2(r.right() - 125.0, r.center().y + 10.0), vec2(230.0, 24.0)); text(&v.p, pos2(b.right(), b.top() - 12.0), Align2::RIGHT_CENTER, said, 14.0, 560.0, th.text2); let (n, end) = slider(ui, &v.p, &mut self.m, &th, Id::unique(("slide", name)), name, said, b, k, v.live); if end { self.cfg.save() } n }
}
