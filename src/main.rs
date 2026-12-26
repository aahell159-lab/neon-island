#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui::{self, epaint::Vertex, pos2, vec2, Align2, Color32 as C, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Vec2};
use lofty::prelude::*;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::{f32::consts::TAU, fs::File, io::BufReader, path::PathBuf, sync::mpsc, time::Duration};

// Tab lights from the "Flow Tab Bar" style; island, records and spring from "Record Island"
const ACC: [C; 5] = [C::from_rgb(140, 102, 255), C::from_rgb(51, 191, 255), C::from_rgb(255, 158, 51), C::from_rgb(255, 82, 153), C::from_rgb(77, 255, 178)];
const MUTED: C = C::from_rgb(142, 142, 147);

struct Track { path: PathBuf, title: String, artist: String, secs: f32, art: Option<egui::ColorImage>, tex: Option<TextureHandle> }

fn cover(f: &lofty::file::TaggedFile, size: u32) -> Option<egui::ColorImage> {
    let tag = f.primary_tag().or_else(|| f.first_tag())?;
    let img = image::load_from_memory(tag.pictures().first()?.data()).ok()?
        .resize_to_fill(size, size, image::imageops::FilterType::Triangle).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([size as usize; 2], img.as_raw()))
}

fn scan(dir: PathBuf, tx: mpsc::Sender<Track>, ctx: egui::Context) {
    std::thread::spawn(move || {
        for e in walkdir::WalkDir::new(dir).into_iter().flatten() {
            let path = e.path();
            let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
            if !["mp3", "flac", "wav", "ogg", "m4a", "aac"].contains(&ext.as_str()) { continue; }
            let mut t = Track { path: path.to_path_buf(), title: path.file_stem().unwrap_or_default().to_string_lossy().into(), artist: "Unknown artist".into(), secs: 0.0, art: None, tex: None };
            if let Ok(f) = lofty::read_from_path(path) {
                t.secs = f.properties().duration().as_secs_f32();
                t.art = cover(&f, 64);
                if let Some(tag) = f.primary_tag().or_else(|| f.first_tag()) {
                    if let Some(v) = tag.title() { t.title = v.to_string(); }
                    if let Some(v) = tag.artist() { t.artist = v.to_string(); }
                }
            }
            if tx.send(t).is_err() { break; }
            ctx.request_repaint();
        }
    });
}

fn dir(a: f32) -> Vec2 { vec2(a.cos(), a.sin()) }
fn mmss(s: f32) -> String { format!("{}:{:02}", s as u32 / 60, s as u32 % 60) }
fn text(p: &Painter, at: Pos2, a: Align2, s: impl ToString, size: f32, c: C) { p.text(at, a, s, FontId::proportional(size), c); }

fn glow(p: &Painter, c: Pos2, r: f32, col: C) {
    let mut m = Mesh::default();
    m.colored_vertex(c, col);
    for i in 0..=32 { m.colored_vertex(c + r * dir(i as f32 / 32.0 * TAU), C::TRANSPARENT); }
    for i in 1..=32 { m.add_triangle(0, i, i + 1); }
    p.add(Shape::mesh(m));
}

fn disc(p: &Painter, c: Pos2, r: f32, angle: f32, tex: Option<&TextureHandle>, hue: usize) {
    p.circle_filled(c, r, C::from_rgb(12, 12, 16));
    let big = r > 40.0;
    if big { for k in 0..14 { p.circle_stroke(c, r * (0.97 - k as f32 * 0.025), Stroke::new(1.0, C::from_white_alpha(14))); } }
    let lr = r * if big { 0.64 } else { 0.9 };
    if let Some(t) = tex {
        let mut m = Mesh::with_texture(t.id());
        m.vertices.push(Vertex { pos: c, uv: pos2(0.5, 0.5), color: C::WHITE });
        for i in 0..=48 {
            let a = i as f32 / 48.0 * TAU;
            m.vertices.push(Vertex { pos: c + lr * dir(a + angle), uv: pos2(0.5, 0.5) + 0.5 * dir(a), color: C::WHITE });
        }
        for i in 1..=48 { m.add_triangle(0, i, i + 1); }
        p.add(Shape::mesh(m));
    } else {
        // guilloche rosette for tracks without a cover
        p.circle_filled(c, lr, ACC[hue % 5].gamma_multiply(0.6));
        for k in 0..12 { p.circle_stroke(c + lr * 0.4 * dir(angle + k as f32 / 12.0 * TAU), lr * 0.55, Stroke::new(1.0, C::from_white_alpha(70))); }
    }
    // fixed conic sheen: it does not turn with the record
    let mut m = Mesh::default();
    for i in 0..=64 {
        let a = i as f32 / 64.0 * TAU;
        let v = ((2.0 * (a - 0.66)).cos().max(0.0).powi(6) * 55.0) as u8;
        let col = C::from_rgba_premultiplied(v, v, v, 0);
        m.colored_vertex(c + r * 0.25 * dir(a), C::TRANSPARENT);
        m.colored_vertex(c + r * dir(a), col);
    }
    for i in 0..64 { let j = i * 2; m.add_triangle(j, j + 1, j + 3); m.add_triangle(j, j + 3, j + 2); }
    p.add(Shape::mesh(m));
    p.circle_filled(c, r * 0.04, C::WHITE);
}

fn eq(p: &Painter, c: Pos2, t: f32, on: bool, col: C) {
    for i in 0..4 {
        let f = i as f32;
        let h = if on { 4.0 + 10.0 * (t * (5.0 + f * 1.7) + f).sin().abs() } else { 3.0 };
        p.rect_filled(Rect::from_center_size(c + vec2(f * 5.0 - 7.5, 0.0), vec2(3.0, h)), 1.0, col);
    }
}

fn bar(ui: &egui::Ui, rect: Rect, id: &str, v: f32, col: C) -> Option<f32> {
    let res = ui.interact(rect.expand(6.0), egui::Id::new(id), Sense::click_and_drag());
    ui.painter().rect_filled(rect, 3.0, C::from_white_alpha(30));
    let fill = Rect::from_min_size(rect.min, vec2(rect.width() * v.clamp(0.0, 1.0), rect.height()));
    ui.painter().rect_filled(fill, 3.0, col);
    ui.painter().circle_filled(fill.right_center(), 6.0, C::WHITE);
    res.interact_pointer_pos().filter(|_| res.clicked() || res.dragged()).map(|m| ((m.x - rect.left()) / rect.width()).clamp(0.0, 1.0))
}

fn button(ui: &egui::Ui, c: Pos2, r: f32, id: &str, col: C) -> bool {
    let res = ui.interact(Rect::from_center_size(c, Vec2::splat(r * 2.0)), egui::Id::new(id), Sense::click());
    glow(ui.painter(), c, r * 1.8, col.gamma_multiply(if res.hovered() { 0.6 } else { 0.25 }));
    ui.painter().circle(c, r, C::from_white_alpha(if res.hovered() { 45 } else { 20 }), Stroke::new(1.0, C::from_white_alpha(60)));
    res.clicked()
}

fn tri(p: &Painter, c: Pos2, s: f32, d: f32) {
    let mut v = vec![c + vec2(-s * 0.6 * d, -s), c + vec2(s * d, 0.0), c + vec2(-s * 0.6 * d, s)];
    if d < 0.0 { v.reverse(); }
    p.add(Shape::convex_polygon(v, C::WHITE, Stroke::NONE));
}

struct App {
    tracks: Vec<Track>, tx: mpsc::Sender<Track>, rx: mpsc::Receiver<Track>,
    _stream: Option<OutputStream>, handle: Option<OutputStreamHandle>, sink: Option<Sink>,
    current: Option<usize>, big: Option<TextureHandle>, query: String,
    volume: f32, angle: f32, phase: f32, open: bool, since: f64, shuffle: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let (tx, rx) = mpsc::channel();
        for d in [dirs::audio_dir(), dirs::download_dir()].into_iter().flatten() { scan(d, tx.clone(), cc.egui_ctx.clone()); }
        let (_stream, handle) = match OutputStream::try_default() { Ok((s, h)) => (Some(s), Some(h)), Err(_) => (None, None) };
        Self { tracks: vec![], tx, rx, _stream, handle, sink: None, current: None, big: None, query: String::new(), volume: 0.8, angle: 0.0, phase: 0.0, open: true, since: 0.3, shuffle: false }
    }

    fn play(&mut self, i: usize, ctx: &egui::Context) {
        self.current = Some(i);
        self.sink = None;
        let path = &self.tracks[i].path;
        self.big = lofty::read_from_path(path).ok().and_then(|f| cover(&f, 384)).map(|a| ctx.load_texture("big", a, TextureOptions::LINEAR));
        let (Some(h), Ok(file)) = (&self.handle, File::open(path)) else { return };
        let (Ok(sink), Ok(src)) = (Sink::try_new(h), Decoder::new(BufReader::new(file))) else { return };
        sink.set_volume(self.volume);
        sink.append(src);
        self.sink = Some(sink);
    }

    fn step(&mut self, d: isize, ctx: &egui::Context) {
        let n = self.tracks.len();
        if n == 0 { return; }
        let next = match self.current {
            None => 0,
            Some(c) if self.shuffle => (c + 1 + (self.phase * 977.0) as usize % (n.max(2) - 1)) % n,
            Some(c) => (c as isize + d).rem_euclid(n as isize) as usize,
        };
        self.play(next, ctx);
    }

    fn draw(&mut self, ui: &mut egui::Ui, playing: bool, now: f64) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let p = ui.painter().clone();
        let t = self.phase;
        for i in 0..5 {
            let f = i as f32;
            let at = vec2(full.width() * (0.5 + 0.45 * (t * 0.11 + f * 1.3).sin()), full.height() * (0.5 + 0.45 * (t * 0.09 + f * 2.1).cos()));
            glow(&p, full.min + at, 320.0, ACC[i].gamma_multiply(0.4));
        }
        // island springs open and closed
        let x = (now - self.since).max(0.0) as f32 * 1.4;
        let s = if x >= 1.5 { 1.0 } else { 1.0 - (-6.5 * x).exp() * (8.5 * x).cos() };
        let k = if self.open { s } else { 1.0 - s.min(1.0) };
        let (w, h) = (egui::lerp(250.0..=full.width() - 28.0, k), egui::lerp(42.0..=full.height() - 24.0, k));
        let isl = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.top()), vec2(w, h));
        let r = egui::lerp(20.0..=34.0, k);
        p.rect(isl, egui::Rounding { nw: 0.0, ne: 0.0, sw: r, se: r }, C::from_rgba_unmultiplied(6, 6, 14, 190), Stroke::new(1.0, C::from_white_alpha(50)));
        // pixel particles drifting over the glass
        for i in 0..100 {
            let f = i as f32;
            let rnd = |k: f32| ((f * k).sin() * 43758.547).fract().abs();
            let y = (rnd(3.1) - t * (0.01 + 0.04 * rnd(7.7))).rem_euclid(1.0);
            let at = vec2(rnd(12.9) * full.width() + (t + f).sin() * 8.0, y * full.height());
            let size = 2.0 + (rnd(5.3) * 3.0).floor();
            p.rect_filled(Rect::from_min_size(full.min + at, Vec2::splat(size)), 0.0, ACC[i % 5].gamma_multiply(0.15 + 0.45 * (t * 2.0 + f).sin().abs()));
        }
        let handle = if k < 0.5 { isl } else { Rect::from_center_size(pos2(isl.center().x, isl.top() + 9.0), vec2(90.0, 18.0)) };
        if ui.interact(handle, egui::Id::new("island"), Sense::click()).clicked() { self.open = !self.open; self.since = now; }
        if k < 0.95 {
            disc(&p, pos2(isl.left() + 26.0, isl.top() + 21.0), 14.0, self.angle, self.big.as_ref(), self.current.unwrap_or(0));
            eq(&p, pos2(isl.right() - 30.0, isl.top() + 21.0), t, playing, C::WHITE);
            return;
        }
        p.rect_filled(Rect::from_center_size(handle.center(), vec2(44.0, 4.0)), 2.0, C::from_white_alpha(70));

        let lw = 390.0;
        let cx = isl.left() + lw / 2.0 + 8.0;
        let rr = (lw * 0.34).min((isl.height() - 260.0) * 0.5);
        let c = pos2(cx - 10.0, isl.top() + 66.0 + rr);
        text(&p, isl.min + vec2(24.0, 22.0), Align2::LEFT_TOP, "Now spinning", 15.0, C::WHITE);
        glow(&p, c, rr * 1.5, ACC[self.current.unwrap_or(0) % 5].gamma_multiply(0.35));
        disc(&p, c, rr, self.angle, self.big.as_ref(), self.current.unwrap_or(0));
        // chrome tonearm: swings onto the record while playing
        let lift = ctx.animate_bool_with_time(egui::Id::new("arm"), playing, 0.6);
        let pivot = c + vec2(rr, -rr * 0.8);
        let tip = pivot + rr * 1.04 * dir(1.54 + 0.3 * lift);
        p.line_segment([pivot, tip], Stroke::new(5.0, C::from_rgb(200, 204, 214)));
        p.circle_filled(pivot, 13.0, C::from_rgb(170, 174, 186));
        p.circle_filled(tip, 7.0, C::WHITE);

        let cur = self.current.and_then(|i| self.tracks.get(i));
        let (title, artist, len) = cur.map_or(("Pick a track".to_string(), String::new(), 0.0), |t| (t.title.clone(), t.artist.clone(), t.secs));
        let y = c.y + rr + 30.0;
        let tp = p.with_clip_rect(Rect::from_x_y_ranges(isl.left() + 20.0..=isl.left() + lw, y - 20.0..=y + 40.0));
        text(&tp, pos2(cx, y), Align2::CENTER_CENTER, title, 20.0, C::WHITE);
        text(&tp, pos2(cx, y + 24.0), Align2::CENTER_CENTER, artist, 13.0, MUTED);
        let pos = self.sink.as_ref().map_or(0.0, |s| s.get_pos().as_secs_f32());
        let prog = if len > 0.0 { pos / len } else { 0.0 };
        let seek = Rect::from_center_size(pos2(cx, y + 54.0), vec2(290.0, 5.0));
        if let Some(v) = bar(ui, seek, "seek", prog, ACC[1]) {
            if let Some(s) = &self.sink { let _ = s.try_seek(Duration::from_secs_f32(v * len)); }
        }
        text(&p, seek.left_bottom() + vec2(0.0, 6.0), Align2::LEFT_TOP, mmss(pos), 11.0, MUTED);
        text(&p, seek.right_bottom() + vec2(0.0, 6.0), Align2::RIGHT_TOP, mmss(len), 11.0, MUTED);
        let by = y + 102.0;
        if button(ui, pos2(cx - 70.0, by), 20.0, "prev", ACC[0]) { self.step(-1, &ctx); }
        tri(&p, pos2(cx - 70.0, by), 7.0, -1.0);
        if button(ui, pos2(cx, by), 28.0, "play", ACC[3]) {
            match &self.sink { Some(s) if s.is_paused() => s.play(), Some(s) => s.pause(), None => self.step(0, &ctx) }
        }
        if playing { for dx in [-6.0, 6.0] { p.rect_filled(Rect::from_center_size(pos2(cx + dx, by), vec2(6.0, 22.0)), 2.0, C::WHITE); } } else { tri(&p, pos2(cx + 2.0, by), 11.0, 1.0); }
        if button(ui, pos2(cx + 70.0, by), 20.0, "next", ACC[1]) { self.step(1, &ctx); }
        tri(&p, pos2(cx + 70.0, by), 7.0, 1.0);
        if button(ui, pos2(cx + 140.0, by), 17.0, "shuffle", if self.shuffle { ACC[4] } else { MUTED }) { self.shuffle = !self.shuffle; }
        text(&p, pos2(cx + 140.0, by), Align2::CENTER_CENTER, "S", 14.0, if self.shuffle { ACC[4] } else { MUTED });
        text(&p, pos2(cx - 110.0, by + 50.0), Align2::LEFT_CENTER, "Volume", 11.0, MUTED);
        if let Some(v) = bar(ui, Rect::from_center_size(pos2(cx + 25.0, by + 50.0), vec2(160.0, 4.0)), "vol", self.volume, ACC[4]) {
            self.volume = v;
            if let Some(s) = &self.sink { s.set_volume(v); }
        }

        // queue
        let left = isl.left() + lw + 24.0;
        let right = isl.right() - 16.0;
        text(&p, pos2(left, isl.top() + 22.0), Align2::LEFT_TOP, format!("Queue    {} tracks", self.tracks.len()), 15.0, C::WHITE);
        if ui.put(Rect::from_min_size(pos2(right - 100.0, isl.top() + 18.0), vec2(100.0, 26.0)), egui::Button::new("Add folder")).clicked() {
            if let Some(d) = rfd::FileDialog::new().pick_folder() { scan(d, self.tx.clone(), ctx.clone()); }
        }
        ui.put(Rect::from_min_max(pos2(left, isl.top() + 54.0), pos2(right, isl.top() + 78.0)), egui::TextEdit::singleline(&mut self.query).hint_text("Search title or artist"));
        let area = Rect::from_min_max(pos2(left, isl.top() + 90.0), pos2(right, isl.bottom() - 20.0));
        if self.tracks.is_empty() { text(&p, area.center(), Align2::CENTER_CENTER, "No tracks yet. Click Add folder.", 14.0, MUTED); }
        let q = self.query.to_lowercase();
        let list: Vec<usize> = (0..self.tracks.len()).filter(|&i| q.is_empty() || self.tracks[i].title.to_lowercase().contains(&q) || self.tracks[i].artist.to_lowercase().contains(&q)).collect();
        let mut pick = None;
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 54.0, list.len(), |ui, range| {
                for &i in &list[range] {
                    let (row, res) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
                    let tr = &self.tracks[i];
                    let on = self.current == Some(i);
                    let p = ui.painter();
                    if on || res.hovered() { p.rect_filled(row.shrink(2.0), 12.0, C::from_white_alpha(if on { 22 } else { 12 })); }
                    disc(p, row.left_center() + vec2(30.0, 0.0), 20.0, if on { self.angle } else { 0.0 }, tr.tex.as_ref(), i);
                    let tp = p.with_clip_rect(Rect::from_min_max(row.min + vec2(60.0, 0.0), row.max - vec2(58.0, 0.0)));
                    text(&tp, row.min + vec2(60.0, 11.0), Align2::LEFT_TOP, &tr.title, 13.0, C::WHITE);
                    text(&tp, row.min + vec2(60.0, 30.0), Align2::LEFT_TOP, &tr.artist, 11.0, MUTED);
                    if on {
                        eq(p, row.right_center() - vec2(30.0, 0.0), t, playing, ACC[i % 5]);
                        p.rect_filled(Rect::from_min_size(row.left_bottom() + vec2(60.0, -6.0), vec2((row.width() - 72.0) * prog.min(1.0), 2.0)), 1.0, ACC[i % 5]);
                    } else {
                        text(p, row.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, mmss(tr.secs), 11.0, MUTED);
                    }
                    if res.clicked() { pick = Some(i); }
                }
            });
        });
        if let Some(i) = pick { self.play(i, &ctx); }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(mut t) = self.rx.try_recv() {
            if self.tracks.iter().any(|x| x.path == t.path) { continue; }
            t.tex = t.art.take().map(|a| ctx.load_texture("art", a, TextureOptions::LINEAR));
            self.tracks.push(t);
        }
        if self.sink.as_ref().is_some_and(|s| s.empty()) { self.step(1, ctx); }
        let playing = self.sink.as_ref().is_some_and(|s| !s.is_paused());
        let (dt, now) = ctx.input(|i| (i.unstable_dt.min(0.1), i.time));
        if playing { self.angle += dt * 1.8; }
        self.phase += dt * if playing { 1.0 } else { 0.35 };
        egui::CentralPanel::default().frame(egui::Frame::none().fill(C::from_rgb(6, 6, 12))).show(ctx, |ui| self.draw(ui, playing, now));
        ctx.request_repaint_after(Duration::from_millis(33));
    }
}

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([940.0, 660.0]).with_min_inner_size([840.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native("Neon Island", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
