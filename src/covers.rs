//! Cover art: fetched and decoded off-thread, cached on disk, uploaded as mipmapped textures and
//! evicted by last use so a huge library doesn't mean huge memory.
use crate::{api::Api, color::Palette, store};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use std::{collections::{HashMap, HashSet}, fs, sync::{Arc, Mutex}, thread};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size { S = 96, M = 420, L = 1000 }
type Key = (String, Size);
struct Tex { tex: TextureHandle, used: u64, bytes: usize, born: f64 }
struct Done { key: Key, img: Option<ColorImage>, pal: Option<Palette> }

pub struct Covers { ctx: Context, map: HashMap<Key, Tex>, asked: HashSet<Key>, pals: HashMap<String, Palette>, jobs: Arc<Mutex<Vec<Key>>>, bell: Sender<()>, rx: Receiver<Done>, frame: u64, now: f64, pub busy: usize }
const BUDGET: usize = 72 << 20;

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
        Covers { ctx, map: HashMap::new(), asked: HashSet::new(), pals: HashMap::new(), jobs, bell, rx, frame: 0, now: 0.0, busy: 0 }
    }
    pub fn begin(&mut self, now: f64) {
        self.frame += 1; self.now = now;
        for d in self.rx.try_iter().take(6) {
            self.busy = self.busy.saturating_sub(1);
            if let Some(p) = d.pal { self.pals.insert(d.key.0.clone(), p); }
            if let Some(i) = d.img {
                let bytes = i.width() * i.height() * 4 * 4 / 3;
                let opt = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                let tex = self.ctx.load_texture("cover", i, opt);
                self.asked.remove(&d.key); self.map.insert(d.key, Tex { tex, used: self.frame, bytes, born: now });
            } // a failed cover stays in `asked`, so it isn't requested again every frame
        }
        if self.frame % 120 == 0 {
            let mut total: usize = self.map.values().map(|t| t.bytes).sum();
            if total > BUDGET {
                let mut old: Vec<_> = self.map.iter().filter(|(_, t)| self.frame - t.used > 90).map(|(k, t)| (t.used, t.bytes, k.clone())).collect(); old.sort_by_key(|o| o.0);
                for (_, b, k) in old { if total <= BUDGET * 3 / 4 { break } self.map.remove(&k); total -= b }
            }
        }
    }
    fn ask(&mut self, id: &str, size: Size) {
        let k = (id.to_owned(), size); if id.is_empty() || self.asked.contains(&k) { return }
        self.asked.insert(k.clone()); self.busy += 1; self.jobs.lock().unwrap().push(k); let _ = self.bell.send(());
    }
    /// Best texture available right now, plus how long it has been there (for fading in).
    pub fn get(&mut self, id: &str, want: Size) -> Option<(TextureId, f32)> {
        let mut best = None;
        for s in [want, Size::M, Size::S, Size::L] {
            if let Some(t) = self.map.get_mut(&(id.to_owned(), s)) { t.used = self.frame; best = Some((t.tex.id(), (self.now - t.born) as f32, s)); break }
        }
        if best.is_none_or(|b| b.2 != want) { self.ask(id, want) }
        best.map(|(t, a, s)| (t, if s == want && s == Size::L { 1.0 } else { a }))
    }
    pub fn palette(&mut self, id: &str) -> Option<Palette> { let p = self.pals.get(id).copied(); if p.is_none() { self.ask(id, Size::M) } p }
}

fn load(api: &Api, (id, size): &Key) -> Option<(ColorImage, Palette)> {
    let path = store::cover_path(&api.server.key(), id, *size as u32);
    let bytes = fs::read(&path).ok().or_else(|| { let b = api.cover(id, *size as u32).ok()?; let _ = fs::create_dir_all(path.parent()?); let _ = fs::write(&path, &b); Some(b) })?;
    let Ok(mut img) = image::load_from_memory(&bytes) else { let _ = fs::remove_file(&path); return None };
    let px = *size as u32; if img.width().max(img.height()) > px * 3 / 2 { img = img.resize(px, px, image::imageops::FilterType::Triangle) }
    // Covers are drawn square; centre-crop anything that isn't.
    let (w, h) = (img.width(), img.height()); if w != h { let m = w.min(h); img = img.crop_imm((w - m) / 2, (h - m) / 2, m, m) }
    let img = img.to_rgba8(); let (w, h) = (img.width() as usize, img.height() as usize);
    Some((ColorImage::from_rgba_unmultiplied([w, h], &img), Palette::extract(&img, w, h)))
}
