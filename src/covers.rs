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
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size { S = 96, M = 420, L = 1000 }
type Key = (String, Size);
struct Tex { tex: TextureHandle, used: u64, bytes: usize, born: f64 }
struct Done { key: Key, img: Option<ColorImage>, pal: Option<Palette> }

pub struct Covers { ctx: Context, map: HashMap<Key, Tex>, asked: HashSet<Key>, retry_at: HashMap<Key, f64>, pals: HashMap<String, Palette>, jobs: Arc<Mutex<Vec<Key>>>, bell: Sender<()>, rx: Receiver<Done>, frame: u64, now: f64, pub busy: usize }
const BUDGET: usize = 72 << 20;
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
        Covers { ctx, map: HashMap::new(), asked: HashSet::new(), retry_at: HashMap::new(), pals: HashMap::new(), jobs, bell, rx, frame: 0, now: 0.0, busy: 0 }
    }
    /// Forgets what is on the graphics card, which goes with the window. The colours stay.
    pub fn let_go(&mut self) { self.map.clear() }
    pub fn begin(&mut self, now: f64) {
        self.frame += 1; self.now = now;
        for d in self.rx.try_iter().take(6) {
            self.busy = self.busy.saturating_sub(1);
            self.asked.remove(&d.key);
            if let Some(p) = d.pal { self.pals.insert(d.key.0.clone(), p); }
            if let Some(i) = d.img {
                let bytes = i.width() * i.height() * 4 * 4 / 3;
                let opt = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                let tex = self.ctx.load_texture("cover", i, opt);
                self.map.insert(d.key, Tex { tex, used: self.frame, bytes, born: now });
            } else {
                self.retry_at.insert(d.key, now + 60.0);
            }
        }
        // Worker repaint requests can merge into one frame even when more than six covers are ready.
        if !self.rx.is_empty() { self.ctx.request_repaint() }
        if self.frame % 120 == 0 {
            self.retry_at.retain(|_, at| *at > now);
            let mut total: usize = self.map.values().map(|t| t.bytes).sum();
            if total > BUDGET {
                let mut old: Vec<_> = self.map.iter().filter(|(_, t)| self.frame - t.used > 90).map(|(k, t)| (t.used, t.bytes, k.clone())).collect(); old.sort_by_key(|o| o.0);
                for (_, b, k) in old { if total <= BUDGET * 3 / 4 { break } self.map.remove(&k); total -= b }
            }
        }
    }
    fn ask(&mut self, id: &str, size: Size) {
        let k = (id.to_owned(), size);
        if id.is_empty() || self.asked.contains(&k) || self.retry_at.get(&k).is_some_and(|at| *at > self.now) { return }
        self.asked.insert(k.clone()); self.busy += 1; self.jobs.lock().unwrap().push(k); let _ = self.bell.send(());
    }
    /// Best texture available right now, plus how long it has been there (for fading in).
    pub fn get(&mut self, id: &str, want: Size) -> Option<(TextureId, f32)> {
        let mut best = None;
        for s in [want, Size::M, Size::L, Size::S] {
            if let Some(t) = self.map.get_mut(&(id.to_owned(), s)) { t.used = self.frame; best = Some((t.tex.id(), (self.now - t.born) as f32, s)); break }
        }
        if best.is_none_or(|b| (b.2 as u32) < want as u32) { self.ask(id, want) }
        best.map(|(t, a, s)| (t, if s == want && s == Size::L { 1.0 } else { a }))
    }
    pub fn palette(&mut self, id: &str) -> Option<Palette> { let p = self.pals.get(id).copied(); if p.is_none() { self.ask(id, Size::M) } p }
}

/// A cover for something drawn outside the window. Waits for the server if it has to.
pub fn picture(api: &Api, id: &str) -> Option<ColorImage> { if id.is_empty() { return None } load(api, &(id.to_owned(), Size::L)).map(|x| x.0) }
/// Opens a picture from the server, unless it would take far more memory than a cover should.
fn decode(b: &[u8]) -> Option<image::DynamicImage> { let mut r = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?; let mut l = image::Limits::default(); l.max_alloc = Some(256 << 20); r.limits(l); crate::guard::safely(|| r.decode().ok()).flatten() }
fn load(api: &Api, (id, size): &Key) -> Option<(ColorImage, Palette)> {
    let disk = disk_cache();
    let account = api.server.key();
    let px = *size as u32;
    for candidate in [Size::S, Size::M, Size::L].map(|s| s as u32).into_iter().filter(|&s| s >= px) {
        let path = store::cover_path(&account, id, candidate);
        let Some(bytes) = disk.lock().unwrap().read(&path) else { continue };
        if let Some(img) = decode(&bytes) { return Some(cover_image(img, px)) }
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
        return Some(cover_image(small, px));
    }
    Some(cover_image(img, px))
}

fn square_cover(img: image::DynamicImage) -> image::DynamicImage {
    // Covers are drawn square; centre-crop anything that isn't.
    let (w, h) = (img.width(), img.height());
    if w == h { return img }
    let side = w.min(h);
    img.crop_imm((w - side) / 2, (h - side) / 2, side, side)
}

fn cover_image(mut img: image::DynamicImage, px: u32) -> (ColorImage, Palette) {
    if img.width().max(img.height()) > px * 3 / 2 { img = img.resize(px, px, image::imageops::FilterType::Triangle) }
    let img = square_cover(img);
    let img = img.to_rgba8(); let (w, h) = (img.width() as usize, img.height() as usize);
    (ColorImage::from_rgba_unmultiplied([w, h], &img), Palette::extract(&img, w, h))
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
