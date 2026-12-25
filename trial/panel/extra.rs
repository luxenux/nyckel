impl Player {
    pub fn picture(&self, to: &str, over: Option<usize>, head: f64, dark: bool, hot: bool) {
        if self.ivars().s.borrow().keys.is_empty() { self.furnish(self.mtm()) } self.dress(); self.name(); { let mut s = self.ivars().s.borrow_mut(); s.pal = s.goal; s.dk = Spring::at(dark as u8 as f32); s.swap = Spring::at(1.0); s.rise = Spring::at(s.wave.is_some() as u8 as f32); s.glyph = Spring::at(s.now.playing as u8 as f32); s.hot = Spring::at(hot as u8 as f32); s.head = head;
            let (sh, rp, pl) = (s.now.shuffle, s.now.repeat != Repeat::Off, s.now.playing); for (n, k) in s.keys.iter_mut().enumerate() { let o = over == Some(n); let sunk = k.what == What::Shuffle && sh || k.what == What::Repeat && rp; k.level = Spring::at(if sunk { -0.85 } else if o { 1.15 } else if k.what == What::Play && pl { 0.55 } else { rest(k.what) }); k.over = Spring::at(o as u8 as f32) } }
        unsafe { let r: Retained<NSBitmapImageRep> = msg_send![NSBitmapImageRep::alloc(), initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(), pixelsWide: (WIDE * 2.0) as isize, pixelsHigh: (TALL * 2.0) as isize, bitsPerSample: 8isize, samplesPerPixel: 4isize, hasAlpha: true, isPlanar: false, colorSpaceName: NSDeviceRGBColorSpace, bytesPerRow: 0isize, bitsPerPixel: 0isize]; r.setSize(NSSize::new(WIDE, TALL));
            self.cacheDisplayInRect_toBitmapImageRep(self.bounds(), &r); let d = r.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()).expect("png"); std::fs::write(to, d.to_vec()).expect("write") }
    }
}
