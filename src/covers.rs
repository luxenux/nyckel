//! Cover art: fetched and decoded off-thread, cached on disk, uploaded as mipmapped textures and
//! evicted by last use so a huge library doesn't mean huge memory.
use crate::{api::Api, color::Palette, store};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use std::{
    collections::{HashMap, HashSet},
    fs, io::{self, Cursor},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// How wide a cover is on the graphics card, in pixels.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Size(u16);
impl Size {
    /// The sizes the server is asked for, and the disk keeps.
    pub const S: Size = Size(96);
    pub const M: Size = Size(420);
    pub const L: Size = Size(1000);
    /// What a cover can be cut down to from those. They lie close together, so one is never much larger than
    /// it is drawn. That takes a fraction of the memory, and looks as sharp.
    const STEPS: [Size; 12] = [Size::S, Size(128), Size(160), Size(192), Size(224), Size(256), Size(320), Size::M, Size(520), Size(640), Size(800), Size::L];
    /// The smallest that stays sharp when drawn `px` wide. The middle size gets stretched a little,
    /// because anything above it has to come from the large picture.
    pub fn fit(px: f32) -> Size { Size::STEPS.into_iter().find(|s| px <= if *s == Size::M { 460.0 } else { s.0 as f32 }).unwrap_or(Size::L) }
    pub fn px(self) -> u32 { self.0 as u32 }
    /// The size to ask for so this one can be cut from it.
    fn source(self) -> Size { [Size::S, Size::M].into_iter().find(|s| *s >= self).unwrap_or(Size::L) }
}
type Key = (String, Size);
struct Tex { tex: TextureHandle, size: Size, used: u64, bytes: usize, born: f64 }
struct Done { key: Key, img: Option<ColorImage>, pal: Option<Palette> }

pub struct Covers { api: Api, keep: Keep, ctx: Context, map: HashMap<String, Vec<Tex>>, room: usize, asked: HashSet<Key>, retry_at: HashMap<Key, f64>, pals: HashMap<String, Palette>, jobs: Arc<Mutex<Vec<Key>>>, bell: Sender<()>, rx: Receiver<Done>, frame: u64, now: f64, pub busy: usize }
const DISK_BUDGET: u64 = 128 << 20;
const MAX_CACHED_COVER: usize = 2 << 20;

impl Covers {
    pub fn new(api: Api, ctx: Context) -> Covers {
        let (bell, ring) = unbounded::<()>(); let (tx, rx) = unbounded(); let jobs: Arc<Mutex<Vec<Key>>> = Default::default();
        for _ in 0..4 {
            let (api, ring, tx, jobs, ctx) = (api.clone(), ring.clone(), tx.clone(), jobs.clone(), ctx.clone());
            thread::Builder::new().name("covers".into()).spawn(move || while ring.recv().is_ok() {
                // Newest request first: what is on screen now beats what was scrolled past.
                let Some(key) = jobs.lock().unwrap().pop() else { continue };
                let (img, pal) = load(&api, &key).map_or((None, None), |(i, p)| (Some(i), Some(p)));
                if tx.send(Done { key, img, pal }).is_err() { break }
                ctx.request_repaint();
            }).expect("spawn cover thread");
        }
        Covers { api, keep: Keep::default(), ctx, map: HashMap::new(), room: 0, asked: HashSet::new(), retry_at: HashMap::new(), pals: HashMap::new(), jobs, bell, rx, frame: 0, now: 0.0, busy: 0 }
    }
    /// Forgets what is on the graphics card, which goes with the window. The colours stay.
    pub fn let_go(&mut self) { self.map.clear() }
    pub fn begin(&mut self, now: f64) {
        self.frame += 1; self.now = now; let mut came = false;
        self.room = self.ctx.input(|i| room(i.viewport_rect().size() * i.pixels_per_point()));
        for d in self.rx.try_iter().take(6) {
            self.busy = self.busy.saturating_sub(1);
            self.asked.remove(&d.key);
            if let Some(p) = d.pal { self.pals.insert(d.key.0.clone(), p); }
            if let Some(i) = d.img {
                let bytes = i.width() * i.height() * 4 * 4 / 3;
                let opt = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                let tex = self.ctx.load_texture("cover", i, opt);
                let (id, size) = d.key; let all = self.map.entry(id).or_default(); all.retain(|t| t.size != size);
                // A sharper copy takes the place of what is already there, without fading in again.
                let born = all.iter().map(|t| t.born).fold(now, f64::min);
                all.push(Tex { tex, size, used: self.frame, bytes, born }); came = true;
            } else {
                self.retry_at.insert((d.key.0, d.key.1.source()), now + 60.0);
            }
        }
        // Worker repaint requests can merge into one frame even when more than six covers are ready.
        if !self.rx.is_empty() { self.ctx.request_repaint() }
        if self.frame % 120 == 0 { self.retry_at.retain(|_, at| *at > now) }
        // Scrolling fast through a large library brings in hundreds of covers a second, so this can't wait.
        if came || self.frame % 120 == 0 { self.make_room() }
    }
    /// Lets go of the covers that have been out of sight the longest, until the rest fit.
    fn make_room(&mut self) {
        let all: Vec<_> = self.map.iter().flat_map(|(id, all)| all.iter().map(move |t| (t.used, t.bytes, id, t.size))).collect(); let total: usize = all.iter().map(|t| t.1).sum(); if total <= self.room { return }
        let gone: HashSet<Key> = spare(all.into_iter().map(|(used, bytes, id, size)| (used, bytes, (id.clone(), size))).collect(), self.frame, total - self.room * 7 / 8).into_iter().collect();
        self.map.retain(|id, all| { all.retain(|t| !gone.contains(&(id.clone(), t.size))); !all.is_empty() });
    }
    fn ask(&mut self, id: &str, size: Size) {
        let k = (id.to_owned(), size);
        if id.is_empty() || self.asked.contains(&k) || self.retry_at.get(&(id.to_owned(), size.source())).is_some_and(|at| *at > self.now) { return }
        self.asked.insert(k.clone()); self.busy += 1; self.jobs.lock().unwrap().push(k); let _ = self.bell.send(());
    }
    /// Best texture available right now, plus how long it has been there (for fading in).
    pub fn get(&mut self, id: &str, want: Size) -> Option<(TextureId, f32)> {
        let best = self.map.get_mut(id).and_then(|all| { let i = nearest(all.iter().map(|t| t.size), want)?; let t = &mut all[i]; t.used = self.frame; Some((t.tex.id(), (self.now - t.born) as f32, t.size)) });
        if best.is_none_or(|b| b.2 < want) { self.ask(id, want) }
        best.map(|(t, age, _)| (t, age))
    }
    /// Sees to it that the cover of what is playing gets onto the disk, where the players and media controls outside the
    /// window take it from. The window only asks for what it draws, and that is nothing while it is hidden or the screen
    /// is locked. The picture itself isn't kept: it would wait in memory for a window that may not be back for days.
    pub fn keep(&mut self, id: &str, have: bool) {
        if !self.keep.due(id, have, self.frame, Instant::now()) { return } let (api, ctx, key) = (self.api.clone(), self.ctx.clone(), (id.to_owned(), Size::M));
        let _ = thread::Builder::new().name("cover".into()).spawn(move || if load(&api, &key).is_some() { ctx.request_repaint() });
    }
    pub fn palette(&mut self, id: &str) -> Option<Palette> { let p = self.pals.get(id).copied(); if p.is_none() { self.ask(id, Size::M) } p }
}

/// When to get a cover that something outside the window shows.
#[derive(Default)]
struct Keep { id: String, frame: u64, at: Option<Instant> }
impl Keep {
    /// Asked all the time, with the frame the window drew last. While it draws it most likely gets the cover by itself, so
    /// it has a moment to do that. After that, once a minute is enough.
    fn due(&mut self, id: &str, have: bool, frame: u64, now: Instant) -> bool {
        let draws = std::mem::replace(&mut self.frame, frame) != frame; if self.id != id { id.clone_into(&mut self.id); self.at = None } if have || id.is_empty() { return false }
        if now < *self.at.get_or_insert(if draws { now + Duration::from_secs(2) } else { now }) { return false } self.at = Some(now + Duration::from_secs(60)); true
    }
}

/// How much memory covers may take: several windows full of them, so scrolling back finds them still there.
fn room(window: egui::Vec2) -> usize { ((window.x * window.y) as usize * 4 * 6).clamp(24 << 20, 72 << 20) }
/// Which of these to let go of to win back `need` bytes, oldest first. What was drawn a moment ago stays, however much it takes.
fn spare<K>(mut all: Vec<(u64, usize, K)>, frame: u64, need: usize) -> Vec<K> {
    all.retain(|t| frame - t.0 > 2); all.sort_by_key(|t| t.0); let mut won = 0;
    all.into_iter().take_while(|t| { let more = won < need; won += t.1; more }).map(|t| t.2).collect()
}
/// The smallest that is large enough, or else the largest there is.
fn nearest(have: impl Iterator<Item = Size>, want: Size) -> Option<usize> { have.enumerate().min_by_key(|(_, s)| if *s >= want { (0, s.0) } else { (1, u16::MAX - s.0) }).map(|x| x.0) }

/// The colours of a cover that is on the disk, for something drawn outside the window.
#[cfg(target_os = "macos")]
pub fn colours(f: &Path) -> Option<Palette> { let i = square_cover(decode(&fs::read(f).ok()?)?).thumbnail_exact(128, 128).into_rgba8(); Some(Palette::extract(&i, 128, 128)) }
/// A cover for something drawn outside the window. Waits for the server if it has to.
pub fn picture(api: &Api, id: &str) -> Option<ColorImage> { if id.is_empty() { return None } load(api, &(id.to_owned(), Size::L)).map(|x| x.0) }
/// Opens a picture from the server, unless it would take far more memory than a cover should.
fn decode(b: &[u8]) -> Option<image::DynamicImage> { let mut r = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?; let mut l = image::Limits::default(); l.max_alloc = Some(256 << 20); r.limits(l); crate::guard::safely(|| r.decode().ok()).flatten() }
fn load(api: &Api, (id, size): &Key) -> Option<(ColorImage, Palette)> {
    let disk = disk_cache();
    let account = api.server.key();
    let px = size.source().px();
    for candidate in [Size::S, Size::M, Size::L].into_iter().filter(|s| s >= size) {
        let path = store::cover_path(&account, id, candidate.px());
        let Some(bytes) = disk.lock().unwrap().read(&path) else { continue };
        if let Some(img) = decode(&bytes) { return Some(cover_image(img, *size)) }
        disk.lock().unwrap().remove(&path);
    }

    let bytes = api.cover(id, px).ok()?;
    let img = decode(&bytes)?;
    let path = store::cover_path(&account, id, px);
    if bytes.len() <= MAX_CACHED_COVER && img.width().max(img.height()) <= px * 3 / 2 {
        disk.lock().unwrap().write(&path, &bytes);
    } else {
        // Some servers return the original even when a thumbnail size was requested.
        let small = square_cover(img.resize(px, px, image::imageops::FilterType::Triangle));
        let mut encoded = Cursor::new(Vec::new());
        let result = if small.color().has_alpha() {
            small.write_to(&mut encoded, image::ImageFormat::Png)
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 88).encode_image(&small)
        };
        if result.is_ok() { disk.lock().unwrap().write(&path, encoded.get_ref()); }
        return Some(cover_image(small, *size));
    }
    Some(cover_image(img, *size))
}

fn square_cover(img: image::DynamicImage) -> image::DynamicImage {
    // Covers are drawn square; centre-crop anything that isn't.
    let (w, h) = (img.width(), img.height());
    if w == h { return img }
    let side = w.min(h);
    img.crop_imm((w - side) / 2, (h - side) / 2, side, side)
}

fn cover_image(mut img: image::DynamicImage, size: Size) -> (ColorImage, Palette) {
    let px = size.source().px();
    if img.width().max(img.height()) > px * 3 / 2 { img = img.resize(px, px, image::imageops::FilterType::Triangle) }
    let img = square_cover(img);
    let img = img.into_rgba8(); let (w, h) = (img.width() as usize, img.height() as usize);
    // The colours come from the whole picture, so they are the same whatever size it is kept at.
    let pal = Palette::extract(&img, w, h); let img = ColorImage::from_rgba_unmultiplied([w, h], &img);
    (shrink(img, size.px()), pal)
}

/// Cuts a picture down to `px` wide, unless it is about that already.
fn shrink(img: ColorImage, px: u32) -> ColorImage {
    let [w, h] = img.resolution(); if w * 8 <= px as usize * 9 { return img }
    let Some(from) = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(w as u32, h as u32, img.as_raw()) else { return img };
    let small = image::imageops::resize(&from, px, px, image::imageops::FilterType::CatmullRom);
    ColorImage::from_rgba_premultiplied([px as usize; 2], &small)
}

fn disk_cache() -> &'static Mutex<DiskCache> {
    static CACHE: OnceLock<Mutex<DiskCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(DiskCache::open(&store::cache_dir().join("covers"), DISK_BUDGET)))
}

struct DiskCover { bytes: u64, used: SystemTime, saved: SystemTime }
struct DiskCache { files: HashMap<PathBuf, DiskCover>, total: u64, limit: u64 }

impl DiskCache {
    fn open(root: &Path, limit: u64) -> Self {
        let mut disk = Self { files: HashMap::new(), total: 0, limit };
        let accounts = fs::read_dir(root).into_iter().flatten().flatten();
        for account in accounts.filter(|a| a.file_type().is_ok_and(|t| t.is_dir())) {
            for entry in fs::read_dir(account.path()).into_iter().flatten().flatten() {
                let path = entry.path();
                let known = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.rsplit_once('-'))
                    .is_some_and(|(_, size)| matches!(size, "96" | "420" | "1000"));
                if !known || !entry.file_type().is_ok_and(|t| t.is_file()) { continue }
                if let Ok(info) = entry.metadata() {
                    let used = info.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    disk.total += info.len();
                    disk.files.insert(path, DiskCover { bytes: info.len(), used, saved: used });
                }
            }
        }
        disk.make_room(0);
        disk
    }

    fn read(&mut self, path: &Path) -> Option<Vec<u8>> {
        let file = self.files.get_mut(path)?;
        let bytes = fs::read(path).ok()?;
        file.used = SystemTime::now();
        // Keep LRU order across launches without touching timestamps for every cache hit.
        if file.used.duration_since(file.saved).is_ok_and(|age| age >= Duration::from_secs(300))
            && fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_modified(file.used)).is_ok() {
            file.saved = file.used;
        }
        Some(bytes)
    }

    fn remove(&mut self, path: &Path) {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return,
            _ => {}
        }
        if let Some(file) = self.files.remove(path) { self.total -= file.bytes }
    }

    fn make_room(&mut self, bytes: u64) {
        if self.total.saturating_add(bytes) <= self.limit { return }
        let mut oldest: Vec<_> = self.files.iter().map(|(path, file)| (file.used, path.clone())).collect();
        oldest.sort_unstable();
        for (_, path) in oldest {
            self.remove(&path);
            if self.total.saturating_add(bytes) <= self.limit { break }
        }
    }

    fn write(&mut self, path: &Path, cover: &[u8]) {
        if cover.len() > MAX_CACHED_COVER || cover.len() as u64 > self.limit { return }
        let Some(parent) = path.parent() else { return };
        let bytes = cover.len() as u64;
        let existing = self.files.get(path).map_or(0, |f| f.bytes);
        self.make_room(bytes.saturating_sub(existing));
        let existing = self.files.get(path).map_or(0, |f| f.bytes);
        if self.total - existing + bytes > self.limit { return }
        let part = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = fs::create_dir_all(parent).and_then(|()| fs::write(&part, cover)).and_then(|()| fs::rename(&part, path));
        if result.is_err() {
            let _ = fs::remove_file(&part);
            return;
        }
        let now = SystemTime::now();
        self.files.insert(path.to_owned(), DiskCover { bytes, used: now, saved: now });
        self.total = self.total - existing + bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_is_as_large_as_it_is_drawn() {
        for (px, size) in [(44.0, 96), (96.0, 96), (97.0, 128), (186.0, 192), (387.0, 420), (460.0, 420), (461.0, 520), (900.0, 1000), (4000.0, 1000)] { assert_eq!(Size::fit(px).px(), size, "{px}") }
        for s in Size::STEPS { assert!([Size::S, Size::M, Size::L].contains(&s.source()) && s.source() >= s) }
        assert_eq!([Size(96), Size(128), Size(420), Size(520)].map(|s| s.source().px()), [96, 420, 420, 1000]);
    }
    #[test]
    fn a_cover_comes_even_if_the_window_draws_nothing() {
        let (mut k, t) = (Keep::default(), Instant::now()); let at = |s| t + Duration::from_secs(s);
        // The window draws, so it gets the first chance.
        assert!(!k.due("a", false, 1, at(0)) && !k.due("a", false, 2, at(1)) && k.due("a", false, 3, at(2)));
        // Hidden: the next song's cover is wanted right away, and once a minute if it doesn't come.
        assert!(!k.due("a", true, 3, at(3)) && k.due("b", false, 3, at(4)) && !k.due("b", false, 3, at(5)) && !k.due("b", false, 3, at(63)) && k.due("b", false, 3, at(64)));
        // Nothing to get.
        assert!(!k.due("c", true, 3, at(65)) && !k.due("", false, 3, at(66)));
    }
    #[test]
    fn the_nearest_size_stands_in_until_the_right_one_is_there() {
        let of = |have: &[u16], want| nearest(have.iter().map(|s| Size(*s)), Size(want)).map(|i| have[i]);
        assert_eq!(of(&[], 192), None); assert_eq!(of(&[96, 192, 420], 192), Some(192));
        assert_eq!(of(&[96, 1000, 420], 192), Some(420)); assert_eq!(of(&[96, 192], 420), Some(192));
    }
    #[test]
    fn covers_on_screen_are_never_let_go() {
        let all = || vec![(100, 10, "now"), (99, 10, "just now"), (40, 10, "a while ago"), (7, 10, "long ago")];
        assert_eq!(spare(all(), 100, 5), ["long ago"]); assert_eq!(spare(all(), 100, 11), ["long ago", "a while ago"]); assert_eq!(spare(all(), 100, 999), ["long ago", "a while ago"]);
        assert_eq!(room(egui::vec2(1440.0, 900.0)), 1440 * 900 * 24); assert_eq!(room(egui::vec2(7680.0, 4320.0)), 72 << 20); assert_eq!(room(egui::Vec2::ZERO), 24 << 20);
    }
    #[test]
    fn a_smaller_cover_keeps_the_colours_of_the_whole_one() {
        let img = || image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(420, 420, |x, y| image::Rgb([(x / 2) as u8, (y / 2) as u8, 120])));
        let (whole, a) = cover_image(img(), Size::M); let (small, b) = cover_image(img(), Size(192));
        assert_eq!((whole.resolution(), small.resolution()), ([420; 2], [192; 2])); assert_eq!(format!("{a:?}"), format!("{b:?}"));
        let (p, q) = (small[(96, 96)], whole[(210, 210)]); for (p, q) in p.to_array().into_iter().zip(q.to_array()) { assert!(p.abs_diff(q) <= 2, "{p} {q}") }
        // Nothing to win by cutting down what is nearly the right size, and small pictures aren't blown up.
        assert_eq!(shrink(ColorImage::filled([430; 2], egui::Color32::RED), 420).resolution(), [430; 2]); assert_eq!(shrink(ColorImage::filled([50; 2], egui::Color32::RED), 96).resolution(), [50; 2]);
    }

    #[test]
    fn disk_budget_keeps_the_recently_used_covers() {
        let root = std::env::temp_dir().join(format!("nyckel-covers-{}", crate::api::random_hex(8)));
        let first = root.join("first");
        let second = root.join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let old = first.join("old-96");
        let used = first.join("used-420");
        let other = second.join("other-420");
        let new = second.join("new-1000");
        let now = SystemTime::now();
        for (i, path) in [&old, &used, &other].into_iter().enumerate() {
            fs::write(path, [1; 4]).unwrap();
            fs::OpenOptions::new().write(true).open(path).unwrap()
                .set_modified(now - Duration::from_secs(600 - i as u64)).unwrap();
        }

        let mut disk = DiskCache::open(&root, 8);
        assert!(!old.exists());
        assert_eq!(disk.read(&used), Some(vec![1; 4]));
        disk.write(&new, &[2; 4]);
        assert_eq!(disk.read(&new), Some(vec![2; 4]));
        assert!(!other.exists());
        assert!(used.exists());
        assert_eq!(disk.total, 8);
        fs::remove_dir_all(root).unwrap();
    }
}
