//! Presentation-only command history and damage; canonical UI values stay in App.
use super::*;
const SCREEN: Rect = Rect(0, 0, 800, 480);
const TILE: i32 = 16;
#[derive(Clone, Debug, PartialEq)]
pub struct UploadPlan {
    regions: [Rect; 4],
    count: usize,
}
impl Default for UploadPlan {
    fn default() -> Self {
        Self {
            regions: [Rect(0, 0, 0, 0); 4],
            count: 0,
        }
    }
}
impl UploadPlan {
    pub fn regions(&self) -> &[Rect] {
        &self.regions[..self.count]
    }
    pub fn bytes(&self) -> usize {
        self.regions()
            .iter()
            .map(|r| (r.2 * r.3) as usize * 4)
            .sum()
    }
}
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Op {
    Rect(Rect, Ink),
    RectBatch(Vec<(Rect, Ink)>),
    Round(Rect, i32, Ink),
    Line(i32, i32, i32, i32, Ink),
    Disc(f32, f32, f32, Ink),
    Triangle(f32, i32, f32, i32, Ink),
    Stroke(Vec<(f32, f32)>, i32, Ink),
    StrokeAa(Vec<(f32, f32)>, f32, Ink),
    CoveredStroke(Rc<StrokeMask>, Ink),
    StrokeBundle(Rc<stroke_bundle::Bundle>),
    DiscAa(f32, f32, f32, Ink),
    Arc(f32, f32, f32, f32, f32, f32, Ink),
    Dash((f32, f32), f32, bool, Ink),
    Text(Face, i32, i32, u16, String, Ink),
    Dim(Rect, f32),
    Bitmap(Rect, Vec<u8>),
    Columns(Rc<ColumnPicture>, Ink),
    TintedColumns(Box<TintedColumns>),
}
#[derive(PartialEq, Debug)]
struct Entry {
    group: u64,
    clip: Rect,
    bounds: Rect,
    op: Op,
}
impl Entry {
    fn tint_damage(&self, next: &Self, damage: &mut Damage) -> bool {
        let (Op::TintedColumns(a), Op::TintedColumns(b)) = (&self.op, &next.op) else {
            return false;
        };
        if self.clip != next.clip || a.picture != b.picture || a.color != b.color {
            return false;
        }
        for (old, new) in a.tints.iter().zip(&b.tints) {
            if old != new {
                for tint in [old, new] {
                    damage.mark(
                        Rect(
                            tint.start,
                            a.picture.bounds.1,
                            (tint.end - tint.start).max(0),
                            a.picture.bounds.3,
                        )
                        .intersection(self.bounds),
                    );
                }
            }
        }
        true
    }
}
#[derive(Default)]
struct Frame {
    entries: Vec<Entry>,
    groups: HashMap<u64, Vec<usize>>,
    order: Vec<u64>,
    run_start: usize,
}
impl Frame {
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.run_start = 0;
        for indices in self.groups.values_mut() {
            indices.clear();
        }
    }
    fn finish_group(&mut self) {
        if let Some(group) = self.order.last() {
            self.groups
                .entry(*group)
                .or_default()
                .extend(self.run_start..self.entries.len());
        }
        self.run_start = self.entries.len();
    }
    fn push(&mut self, e: Entry) {
        if self.order.last() != Some(&e.group) {
            // Index one contiguous run, rather than hashing every primitive.
            self.finish_group();
            self.order.push(e.group);
        }
        self.entries.push(e);
    }
}
#[derive(Clone)]
struct Damage([bool; 1500]);
impl Default for Damage {
    fn default() -> Self {
        Self([false; 1500])
    }
}
impl Damage {
    fn all(&mut self) {
        self.0.fill(true);
    }
    fn mark(&mut self, r: Rect) {
        let r = r.intersection(SCREEN);
        if r.2 == 0 || r.3 == 0 {
            return;
        }
        for y in r.1 / TILE..=(r.1 + r.3 - 1) / TILE {
            for x in r.0 / TILE..=(r.0 + r.2 - 1) / TILE {
                self.0[(y * 50 + x) as usize] = true;
            }
        }
    }
    fn union(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a |= b;
        }
    }
    fn bounds(&self) -> Option<Rect> {
        let mut r = None;
        for (i, on) in self.0.iter().enumerate() {
            if *on {
                r = Some(union(
                    r,
                    Rect((i % 50) as i32 * TILE, (i / 50) as i32 * TILE, TILE, TILE),
                ));
            }
        }
        r
    }
    fn rectangles(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        for y in 0..30 {
            let mut x = 0;
            while x < 50 {
                if !self.0[y * 50 + x] {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < 50 && self.0[y * 50 + x] {
                    x += 1;
                }
                let r = Rect(
                    start as i32 * TILE,
                    y as i32 * TILE,
                    (x - start) as i32 * TILE,
                    TILE,
                );
                if let Some(old) = out
                    .iter_mut()
                    .rev()
                    .find(|old| old.0 == r.0 && old.2 == r.2 && old.1 + old.3 == r.1)
                {
                    old.3 += TILE;
                } else {
                    out.push(r);
                }
            }
        }
        out
    }
}
#[derive(Default)]
pub(super) struct Retained {
    recording: bool,
    pub(super) replaying: bool,
    group: u64,
    frame: Frame,
    previous: Option<Frame>,
    palette: Option<(Theme, u8)>,
    pending: Damage,
    pub(super) last_regions: usize,
    last_pixels: usize,
    #[cfg(test)]
    last_damage: Vec<Rect>,
}
fn union(a: Option<Rect>, b: Rect) -> Rect {
    a.map_or(b, |a| {
        let x = a.0.min(b.0);
        let y = a.1.min(b.1);
        Rect(
            x,
            y,
            (a.0 + a.2).max(b.0 + b.2) - x,
            (a.1 + a.3).max(b.1 + b.3) - y,
        )
    })
}
fn hit(a: Rect, b: Rect) -> bool {
    a.intersection(b).2 > 0 && a.intersection(b).3 > 0
}
pub(super) fn points_bounds(points: &[(f32, f32)], pad: f32) -> Rect {
    if points.is_empty() {
        return Rect(0, 0, 0, 0);
    }
    if !pad.is_finite() || points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return SCREEN;
    }
    let x = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
    let y = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let xx = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
    let yy = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    Rect(
        (x - pad).floor() as i32,
        (y - pad).floor() as i32,
        (xx + pad).ceil() as i32 - (x - pad).floor() as i32 + 1,
        (yy + pad).ceil() as i32 - (y - pad).floor() as i32 + 1,
    )
}
impl Painter {
    #[cfg(test)]
    pub(crate) fn retained_stats(&self) -> (usize, usize, usize) {
        (
            self.retained.last_regions,
            self.retained.last_pixels,
            self.retained
                .previous
                .as_ref()
                .map_or(0, |f| f.entries.len()),
        )
    }
    #[cfg(test)]
    pub(crate) fn repaint_regions(&self) -> &[Rect] {
        &self.retained.last_damage
    }
    pub fn begin_frame(&mut self, enabled: bool) {
        self.retained.recording = enabled;
        self.retained.group = 0;
        self.retained.frame.clear();
        self.scene_pass = ScenePass::All;
        self.dynamic_scope = false;
        if !enabled {
            self.retained.previous = None;
            self.retained.pending.all();
        }
    }
    pub(super) fn recording(&self) -> bool {
        self.retained.recording
    }
    pub(super) fn record(&mut self, bounds: Rect, op: Op) -> bool {
        if !self.recording() {
            return false;
        }
        let clip = if matches!(op, Op::Dim(..) | Op::Bitmap(..)) {
            SCREEN
        } else {
            self.clip.intersection(SCREEN)
        };
        let bounds = bounds.intersection(clip);
        if bounds.2 > 0 && bounds.3 > 0 {
            self.retained.frame.push(Entry {
                group: self.retained.group,
                clip,
                bounds,
                op,
            });
        }
        true
    }
    pub fn group(&mut self, id: u64, draw: impl FnOnce(&mut Self)) {
        let old = self.retained.group;
        self.retained.group = id;
        draw(self);
        self.retained.group = old;
    }
    /// Reuse a prepared composition without building it on the live UI path.
    pub fn reuse_stroke_bundle(&mut self, slot: &'static str, version: Vec<u32>) -> bool {
        if !self.recording() {
            return false;
        }
        let key = stroke_bundle::Key::new(self, slot, version);
        if let Some(bundle) = self.keyed_bundle(&key) {
            self.record(bundle.bounds, Op::StrokeBundle(bundle));
            true
        } else {
            false
        }
    }
    /// Reuse compiled coverage before rebuilding commands. The version must
    /// describe every drawing argument; the pixels underneath stay live.
    pub fn keyed_stroke_bundle(
        &mut self,
        slot: &'static str,
        version: Vec<u32>,
        draw: impl FnOnce(&mut Self),
    ) {
        if !self.recording() {
            draw(self);
            return;
        }
        let key = stroke_bundle::Key::new(self, slot, version);
        if let Some(bundle) = self.keyed_bundle(&key) {
            self.record(bundle.bounds, Op::StrokeBundle(bundle));
            return;
        }
        #[cfg(test)]
        if slot.starts_with("rack-cables") {
            let _miss = crate::draw::tests::measure(self, 31);
        }
        let before = self.retained.frame.entries.len();
        self.stroke_bundle(draw);
        if self.retained.frame.entries.len() == before + 1 {
            if let Op::StrokeBundle(bundle) = &self.retained.frame.entries[before].op {
                self.remember_bundle_key(&bundle.clone(), key);
            }
        }
    }
    pub fn stroke_bundle(&mut self, draw: impl FnOnce(&mut Self)) {
        if !self.recording() {
            draw(self);
            return;
        }
        let outer = std::mem::take(&mut self.retained.frame);
        draw(self);
        let inner = std::mem::replace(&mut self.retained.frame, outer);
        let clip = self.clip.intersection(SCREEN);
        if inner.entries.is_empty() {
            return;
        }
        if inner.entries.len() >= u16::MAX as usize
            || inner.entries.iter().any(|e| {
                e.clip != clip
                    || e.group != self.retained.group
                    || !matches!(
                        e.op,
                        Op::CoveredStroke(..) | Op::DiscAa(..) | Op::Arc(..) | Op::StrokeBundle(..)
                    )
            })
        {
            for e in inner.entries {
                self.retained.frame.push(e);
            }
            return;
        }
        let bounds = inner
            .entries
            .iter()
            .fold(None, |r, e| Some(union(r, e.bounds)))
            .unwrap();
        let strokes = inner
            .entries
            .into_iter()
            .map(|e| match e.op {
                Op::CoveredStroke(mask, color) => {
                    stroke_bundle::Layer::Mask(mask, color.color().rgb(self.theme, self.brightness))
                }
                Op::StrokeBundle(bundle) => stroke_bundle::Layer::Bundle(bundle),
                op => {
                    let (mask, color) = self.bundle_shape(op);
                    stroke_bundle::Layer::Mask(mask, color.rgb(self.theme, self.brightness))
                }
            })
            .collect();
        let bundle = self.prepare_stroke_bundle(strokes, clip, bounds);
        self.record(bundle.bounds, Op::StrokeBundle(bundle));
    }
    pub fn finish_frame(&mut self) {
        if !self.recording() {
            return;
        }
        self.retained.recording = false;
        let mut frame = std::mem::take(&mut self.retained.frame);
        frame.finish_group();
        let old = self.retained.previous.take();
        let mut damage = Damage::default();
        let palette = (self.theme, self.brightness);
        if self.retained.palette != Some(palette)
            || old.as_ref().is_none_or(|old| old.order != frame.order)
        {
            damage.all();
        } else if let Some(old) = &old {
            for group in old.groups.keys() {
                let a = old.groups.get(group).map(Vec::as_slice).unwrap_or(&[]);
                let b = frame.groups.get(group).map(Vec::as_slice).unwrap_or(&[]);
                for n in 0..a.len().max(b.len()) {
                    let before = a.get(n).map(|i| &old.entries[*i]);
                    let after = b.get(n).map(|i| &frame.entries[*i]);
                    if before != after {
                        if let (Some(before), Some(after)) = (before, after) {
                            if before.tint_damage(after, &mut damage) {
                                continue;
                            }
                        }
                        if let Some(e) = before {
                            damage.mark(e.bounds);
                        }
                        if let Some(e) = after {
                            damage.mark(e.bounds);
                        }
                    }
                }
            }
            for (group, indices) in &frame.groups {
                if !old.groups.contains_key(group) {
                    for i in indices {
                        damage.mark(frame.entries[*i].bounds);
                    }
                }
            }
        }
        let regions = damage.rectangles();
        self.retained.last_regions = regions.len();
        self.retained.last_pixels = regions.iter().map(|r| (r.2 * r.3) as usize).sum();
        self.replay(&frame, &regions);
        #[cfg(test)]
        {
            self.retained.last_damage = regions;
        }
        self.retained.pending.union(&damage);
        self.retained.palette = Some(palette);
        self.retained.previous = Some(frame);
        if let Some(mut old) = old {
            old.clear();
            self.retained.frame = old;
        }
    }
    fn replay(&mut self, frame: &Frame, regions: &[Rect]) {
        let clip = self.clip;
        let recording = self.retained.recording;
        let opaque = self.clip_opaque;
        self.retained.recording = false;
        self.retained.replaying = true;
        for region in regions {
            self.clip_opaque = false;
            for e in &frame.entries {
                if hit(e.bounds, *region) {
                    self.clip = e.clip.intersection(*region);
                    #[cfg(test)]
                    let _stroke_class = match &e.op {
                        Op::StrokeAa(..) => {
                            let kind = if e.group == 0 {
                                37
                            } else if e.group & !0xffff == 0x524b43540000 {
                                38
                            } else if e.group & !0xffff == 0x53540000
                                || e.group & !0xffff == 0x52480000
                            {
                                39
                            } else if e.group == 0x53434154544552 {
                                40
                            } else {
                                42
                            };
                            crate::draw::tests::measure(self, kind)
                        }
                        Op::CoveredStroke(..) => crate::draw::tests::measure(self, 41),
                        _ => None,
                    };
                    match &e.op {
                        Op::Rect(r, c) => {
                            let painted = self.paint_enabled();
                            self.rect(*r, c.color());
                            if painted && r.intersection(self.clip) == *region {
                                self.clip_opaque = true;
                            }
                        }
                        Op::RectBatch(rects) => {
                            for (r, c) in rects {
                                self.rect(*r, c.color());
                            }
                        }
                        Op::Round(r, n, c) => self.round_rect(*r, *n, c.color()),
                        Op::Line(a, b, c, d, color) => self.line(*a, *b, *c, *d, color.color()),
                        Op::Disc(x, y, r, c) => self.disc(*x, *y, *r, c.color()),
                        Op::DiscAa(x, y, r, c) => self.disc_aa(*x, *y, *r, c.color()),
                        Op::Triangle(x, y, w, h, c) => self.triangle_up(*x, *y, *w, *h, c.color()),
                        Op::Stroke(p, w, c) => self.stroke(p, *w, c.color()),
                        Op::StrokeAa(p, w, c) => self.stroke_aa(p, *w, c.color()),
                        Op::CoveredStroke(mask, c) => self.covered_stroke(mask, c.color()),
                        Op::StrokeBundle(bundle) => self.paint_stroke_bundle(bundle),
                        Op::Arc(x, y, r, a, b, w, c) => self.arc(*x, *y, *r, *a, *b, *w, c.color()),
                        Op::Dash(a, b, v, c) => self.dashes_aa(*a, *b, *v, c.color()),
                        Op::Text(f, x, y, s, t, c) => {
                            self.text_in(*f, *x, *y, *s, t, c.color());
                        }
                        Op::Dim(r, f) => self.dim(*r, *f),
                        Op::Columns(picture, color) => self.columns(picture, color.color()),
                        Op::TintedColumns(columns) => {
                            self.tinted_columns(&columns.picture, columns.color, columns.tints)
                        }
                        Op::Bitmap(r, p) => {
                            self.clip_opaque = false;
                            let clipped = r.intersection(self.clip);
                            for y in clipped.1..clipped.1 + clipped.3 {
                                let from = ((y - r.1) * r.2 + clipped.0 - r.0) as usize * 4;
                                let to = (y * 800 + clipped.0) as usize * 4;
                                let width = clipped.2 as usize * 4;
                                self.pixels[to..to + width].copy_from_slice(&p[from..from + width]);
                            }
                        }
                    }
                }
            }
        }
        self.retained.recording = recording;
        self.retained.replaying = false;
        self.clip = clip;
        self.clip_opaque = opaque;
    }
    /// The strip's legacy rate fallback saves pixels part-way through drawing.
    /// Materialize that small region before its existing save, never a full frame.
    pub fn flush_region(&mut self, r: Rect) {
        if !self.recording() {
            return;
        }
        let frame = std::mem::take(&mut self.retained.frame);
        self.replay(&frame, &[r.intersection(SCREEN)]);
        self.retained.frame = frame;
    }
    pub fn pending_upload(&self) -> Option<Rect> {
        self.retained.pending.bounds().map(|r| {
            // SDL GLES2 allocates and copies every row when width*4 != pitch.
            // The observed wide spans are 688..784px. At 80% width, widening
            // adds at most 25% GPU data and eliminates that full packing copy.
            // Keep narrow updates (notably Parts) narrow; CPU damage is unchanged.
            if r.2 >= 640 {
                Rect(0, r.1, 800, r.3)
            } else {
                r
            }
        })
    }
    pub fn pending_uploads(&self) -> UploadPlan {
        let Some(bounds) = self.pending_upload() else {
            return UploadPlan::default();
        };
        let single = UploadPlan {
            regions: [bounds, Rect(0, 0, 0, 0), Rect(0, 0, 0, 0), Rect(0, 0, 0, 0)],
            count: 1,
        };
        // Bound both driver calls and planning work. Merge each fifth region
        // into the pair requiring the least extra area; ties keep screen order.
        let mut regions = [Rect(0, 0, 0, 0); 5];
        let mut count = 0;
        for region in self.retained.pending.rectangles() {
            regions[count] = region;
            count += 1;
            if count == 5 {
                let mut best = (i32::MAX, 0, 1, Rect(0, 0, 0, 0));
                for i in 0..count {
                    for j in i + 1..count {
                        let merged = union(Some(regions[i]), regions[j]);
                        let extra = merged.2 * merged.3
                            - regions[i].2 * regions[i].3
                            - regions[j].2 * regions[j].3;
                        if extra < best.0 {
                            best = (extra, i, j, merged);
                        }
                    }
                }
                regions[best.1] = best.3;
                regions.copy_within(best.2 + 1..count, best.2);
                count -= 1;
            }
        }
        let split = UploadPlan {
            regions: regions[..4].try_into().unwrap(),
            count,
        };
        // A smaller reduction does not justify more driver submissions.
        if split.count > 1 && split.bytes() * 2 <= single.bytes() {
            split
        } else {
            single
        }
    }
    /// SDL GLES2 otherwise allocates a packed temporary for every narrow ROI.
    /// Full-width/direct frames borrow the framebuffer; narrow regions reuse
    /// the caller's single transport buffer. No framebuffer comparison occurs.
    pub fn upload_data<'a>(&'a self, r: Rect, scratch: &'a mut Vec<u8>) -> (&'a [u8], usize) {
        let pitch = r.2 as usize * 4;
        if r.0 == 0 && r.2 == 800 {
            let start = r.1 as usize * 3200;
            return (&self.pixels[start..start + r.3 as usize * 3200], 3200);
        }
        let required = pitch * r.3 as usize;
        if required > scratch.len() {
            scratch.resize(required, 0);
        }
        for (row, target) in scratch[..required].chunks_exact_mut(pitch).enumerate() {
            let start = ((r.1 as usize + row) * 800 + r.0 as usize) * 4;
            target.copy_from_slice(&self.pixels[start..start + pitch]);
        }
        (&scratch[..required], pitch)
    }
    pub fn uploaded(&mut self) {
        self.retained.pending = Damage::default();
    }
    pub fn force_full_upload(&mut self) {
        self.retained.pending.all();
    }
    pub(super) fn record_text(
        &mut self,
        face: Face,
        x: i32,
        y: i32,
        size: u16,
        text: &str,
        color: Color,
    ) -> Option<i32> {
        if !self.recording() {
            return None;
        }
        let mut px = x as f32;
        let mut bounds = None;
        for ch in text.chars() {
            let m = self
                .glyphs
                .get(&(face, ch, size))
                .map(|(m, _)| *m)
                .unwrap_or_else(|| self.font(face).metrics(ch, self.px(face, size)));
            if m.width > 0 && m.height > 0 {
                bounds = Some(union(
                    bounds,
                    Rect(
                        px.round() as i32 + m.xmin,
                        y + size as i32 - m.height as i32 - m.ymin,
                        m.width as i32,
                        m.height as i32,
                    ),
                ));
            }
            px += m.advance_width;
        }
        self.record(
            bounds.unwrap_or(Rect(x, y, 0, 0)),
            Op::Text(face, x, y, size, text.into(), self.ink(color)),
        );
        Some(px.round() as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opaque_region_proof_preserves_unknown_clipped_and_restored_alpha() {
        fn masks(p: &mut Painter) {
            p.stroke_aa(&[(3., 70.), (111., 9.)], 1.3, BLUE);
            p.cached_stroke_aa(&[(8., 8.), (100., 65.)], 3.6, BLUE);
            p.stroke_bundle(|p| {
                p.disc_aa(65.5, 35.25, 10., AMBER);
                p.circle(65.5, 35.25, 10., 1.6, INK);
            });
        }
        fn scene(p: &mut Painter, case: usize) {
            if case != 0 {
                p.rect(SCREEN, BACKGROUND);
            }
            masks(p);
            if case >= 2 {
                p.restore(Rect(0, 0, 120, 90), &vec![19; 120 * 90 * 4]);
                if case == 3 {
                    p.clip(Some(Rect(20, 20, 30, 20)));
                    p.rect(SCREEN, BACKGROUND);
                    p.clip(None);
                }
                p.dim(Rect(0, 0, 60, 40), 0.7);
                masks(p);
            }
        }
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        for theme in [Theme::Dark, Theme::White] {
            for case in 0..4 {
                for painter in [&mut p, &mut q] {
                    painter.begin_frame(false);
                    painter.theme = theme;
                    painter.brightness = 57;
                    painter.clip(None);
                    painter.skipped_alpha_regions = 0;
                    for (i, byte) in painter.pixels.iter_mut().enumerate() {
                        *byte = (i % 251) as u8;
                    }
                }
                p.begin_frame(true);
                scene(&mut p, case);
                p.finish_frame();
                scene(&mut q, case);
                assert_eq!(p.pixels, q.pixels, "{theme:?} case{case}");
                assert_eq!(p.skipped_alpha_regions, if case == 0 { 0 } else { 2 });
                assert!(!p.clip_opaque, "proof must not escape replay");
            }
        }
        // Only the first dirty region has an opaque background. Reusing its
        // proof in the adjacent region would omit required zero-coverage alpha.
        let regions = [Rect(0, 0, 60, 80), Rect(60, 0, 60, 80)];
        for painter in [&mut p, &mut q] {
            painter.begin_frame(false);
            painter.clip(None);
            painter.pixels.fill(19);
            painter.skipped_alpha_regions = 0;
        }
        p.begin_frame(true);
        p.rect(regions[0], BACKGROUND);
        masks(&mut p);
        let frame = std::mem::take(&mut p.retained.frame);
        p.replay(&frame, &regions);
        for region in regions {
            q.clip(Some(region));
            q.rect(regions[0], BACKGROUND);
            masks(&mut q);
        }
        assert_eq!(p.pixels, q.pixels, "dirty-region proof isolation");
        assert_eq!(p.skipped_alpha_regions, 2);
        assert!(!p.clip_opaque);
    }
    #[test]
    fn ordered_rect_batch_preserves_overlaps_clipping_moving_and_cleared_marks() {
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                let mut p = Painter::new().unwrap();
                let mut q = Painter::new().unwrap();
                p.theme = theme;
                q.theme = theme;
                p.brightness = brightness;
                q.brightness = brightness;
                for frame in 0..3 {
                    let marks = if frame == 2 {
                        vec![]
                    } else {
                        vec![
                            (Rect(8 + frame * 10, 8, 10, 10), BACKGROUND),
                            (Rect(9 + frame * 10, 9, 8, 8), GRAIN),
                            (Rect(13 + frame * 10, 11, 10, 10), BACKGROUND),
                            (Rect(14 + frame * 10, 12, 8, 8), GRAIN),
                        ]
                    };
                    p.begin_frame(true);
                    p.rect(SCREEN, BACKGROUND);
                    p.clip(Some(Rect(10, 10, 30, 10)));
                    p.rect_batch(marks.clone());
                    p.clip(None);
                    p.finish_frame();
                    q.rect(SCREEN, BACKGROUND);
                    q.clip(Some(Rect(10, 10, 30, 10)));
                    for (r, c) in marks {
                        q.rect(r, c);
                    }
                    q.clip(None);
                    assert_eq!(p.pixels, q.pixels, "frame {frame}");
                }
            }
        }
    }
    #[test]
    fn ordinary_command_storage_stays_compact_when_tinted_columns_are_recorded() {
        let (op_limit, entry_limit) = if cfg!(target_pointer_width = "32") {
            (32, 72)
        } else {
            (48, 88)
        };
        assert!(std::mem::size_of::<Op>() <= op_limit);
        assert!(std::mem::size_of::<Entry>() <= entry_limit);
    }
    #[test]
    fn tinted_columns_match_legacy_rects_and_keep_moving_damage_narrow() {
        let source = [(0., 1.), (0.5, 0.5), (-0.3, 1.2), (f32::NAN, 0.8)];
        for bounds in [Rect(-2, -5, 16, 30), Rect(790, 465, 16, 30)] {
            for theme in [Theme::Dark, Theme::White] {
                for brightness in [50, 100] {
                    let picture = ColumnPicture::new(bounds, &source, 0.44);
                    let mut p = Painter::new().unwrap();
                    let mut q = Painter::new().unwrap();
                    p.theme = theme;
                    q.theme = theme;
                    p.brightness = brightness;
                    q.brightness = brightness;
                    p.pixels.fill(17);
                    q.pixels.fill(17);
                    let clip = Rect(bounds.0 + 1, bounds.1 + 3, 13, 21);
                    p.clip(Some(clip));
                    q.clip(Some(clip));
                    // Wrapped spotlight and overlapping outside-loop overrides.
                    let tints = [
                        (bounds.0, bounds.0 + 6, BLUE),
                        (bounds.0 + 10, bounds.0 + 16, BLUE),
                        (bounds.0, bounds.0 + 3, INK3),
                        (bounds.0 + 12, bounds.0 + 16, INK3),
                    ]
                    .map(|(start, end, color)| ColumnTint {
                        start,
                        end,
                        color,
                    });
                    p.tinted_columns(&picture, MAIN_WAVEFORM, tints);
                    q.reference_tinted_columns(&picture, MAIN_WAVEFORM, tints);
                    assert_eq!(
                        p.pixels, q.pixels,
                        "legacy clipping/colour/alpha at {bounds:?} {theme:?} {brightness}"
                    );
                }
            }
        }
        let picture = ColumnPicture::new(Rect(0, 0, 544, 424), &vec![(0.2, 0.8); 544], 0.44);
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        for frame in 0..3 {
            let mut tints = [ColumnTint {
                start: 0,
                end: 0,
                color: BLUE,
            }; 4];
            tints[0].start = 32 + frame * 16;
            tints[0].end = tints[0].start + 16;
            p.begin_frame(true);
            q.begin_frame(false);
            p.clear();
            q.clear();
            p.tinted_columns(&picture, MAIN_WAVEFORM, tints);
            q.reference_tinted_columns(&picture, MAIN_WAVEFORM, tints);
            p.finish_frame();
            assert_eq!(p.pixels, q.pixels, "warm moving tint frame {frame}");
            if frame > 0 {
                assert!(
                    p.retained.last_pixels <= 32 * 432,
                    "moving tint damaged {} pixels",
                    p.retained.last_pixels
                );
                assert!(p
                    .retained
                    .last_damage
                    .iter()
                    .all(|r| r.0 >= 32 && r.0 + r.2 <= 80));
            }
            p.uploaded();
        }
    }
    #[test]
    fn retained_column_picture_keeps_clip_alpha_and_old_new_geometry_exact() {
        let source = [(0., 1.), (0.5, 0.5), (-0.2, 0.75), (f32::NAN, 0.8)];
        let picture = ColumnPicture::new(Rect(10, 20, 4, 20), &source, 0.4);
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        p.pixels.fill(17);
        q.pixels.fill(17);
        p.clip(Some(Rect(11, 25, 2, 10)));
        q.clip(Some(Rect(11, 25, 2, 10)));
        p.columns(&picture, BLUE);
        q.rect(Rect(11, 30, 1, 1), BLUE);
        q.rect(Rect(12, 26, 1, 16), BLUE);
        assert!(
            p.pixels == q.pixels,
            "asymmetry, quiet sample, unavailable column, clip and untouched alpha"
        );
        let mut scratch = Vec::new();
        let mut texture = vec![0; 800 * 480 * 4];
        for frame in 0..4 {
            let r = if frame < 2 {
                Rect(10, 20, 4, 20)
            } else {
                Rect(784, 460, 4, 20)
            };
            let image = if frame < 2 {
                picture.clone()
            } else {
                ColumnPicture::new(r, &source, 0.4)
            };
            p.clip(None);
            q.clip(None);
            p.begin_frame(true);
            q.begin_frame(false);
            p.clear();
            q.clear();
            p.clip(Some(r));
            q.clip(Some(r));
            p.columns(&image, BLUE);
            q.rect(Rect(r.0, r.1 + 2, 1, 17), BLUE);
            q.rect(Rect(r.0 + 1, r.1 + 10, 1, 1), BLUE);
            q.rect(Rect(r.0 + 2, r.1 + 6, 1, 16), BLUE);
            p.finish_frame();
            q.finish_frame();
            assert!(p.pixels == q.pixels, "retained column frame{frame}");
            assert_eq!(
                p.retained_stats().2,
                2,
                "one immutable column picture, not per-column commands"
            );
            if frame == 1 {
                assert_eq!(p.retained_stats().1, 0);
            }
            upload(&p, &mut texture, &mut scratch);
            assert!(texture == p.pixels);
            p.uploaded();
        }
    }
    fn upload(p: &Painter, texture: &mut [u8], scratch: &mut Vec<u8>) {
        for &r @ Rect(x, y, w, h) in p.pending_uploads().regions() {
            let (data, pitch) = p.upload_data(r, scratch);
            assert_eq!(pitch, w as usize * 4);
            for row in 0..h as usize {
                let target = ((y as usize + row) * 800 + x as usize) * 4;
                texture[target..target + pitch]
                    .copy_from_slice(&data[row * pitch..(row + 1) * pitch]);
            }
        }
    }
    #[test]
    fn bounded_split_uploads_reconstruct_sparse_dense_and_pending_frames() {
        let mut p = Painter::new().unwrap();
        let mut scratch = Vec::new();
        for changes in [
            vec![Rect(0, 0, 800, 480)],
            vec![Rect(1, 1, 3, 3), Rect(790, 472, 10, 8)],
            vec![
                Rect(0, 0, 16, 16),
                Rect(784, 0, 16, 16),
                Rect(0, 464, 16, 16),
                Rect(784, 464, 16, 16),
            ],
            (0..12)
                .map(|i| Rect(i * 64, (i % 3) * 160, 16, 16))
                .collect(),
            vec![Rect(0, 0, 384, 480), Rect(400, 0, 400, 480)],
            (0..30)
                .flat_map(|y| {
                    (0..50)
                        .filter(move |x| (x + y) % 2 == 0)
                        .map(move |x| Rect(x * 16, y * 16, 16, 16))
                })
                .collect(),
        ] {
            p.uploaded();
            for (i, pixel) in p.pixels.chunks_exact_mut(4).enumerate() {
                pixel.copy_from_slice(&[(i % 251) as u8, (i % 199) as u8, (i % 97) as u8, 255]);
            }
            let mut texture = p.pixels.clone();
            for &r in &changes {
                p.retained.pending.mark(r);
                for y in r.1..r.1 + r.3 {
                    for x in r.0..r.0 + r.2 {
                        let i = (y * 800 + x) as usize * 4;
                        p.pixels[i..i + 4].copy_from_slice(&[9, 45, 127, 255]);
                    }
                }
            }
            let plan = p.pending_uploads();
            assert!((1..=4).contains(&plan.regions().len()));
            assert_eq!(plan, p.pending_uploads(), "deterministic plans");
            let single = p.pending_upload().unwrap();
            if plan.regions().len() > 1 {
                assert!(plan.bytes() * 2 <= (single.2 * single.3 * 4) as usize);
            }
            if changes.len() == 2 && changes[0].2 == 3 {
                assert_eq!(
                    plan.regions().len(),
                    2,
                    "distant bottom row must not upload the middle"
                );
            }
            if changes.len() == 4 {
                assert_eq!(plan.regions().len(), 4);
            }
            upload(&p, &mut texture, &mut scratch);
            assert_eq!(
                texture, p.pixels,
                "independent RGBA decoding for {changes:?}"
            );
            // A partial driver submission must not acknowledge pending work.
            // Accumulate a later CPU render before the successful retry.
            p.retained.pending.mark(Rect(416, 224, 16, 16));
            let i = (231 * 800 + 423) * 4;
            p.pixels[i..i + 4].copy_from_slice(&[211, 117, 31, 255]);
            upload(&p, &mut texture, &mut scratch);
            assert_eq!(
                texture, p.pixels,
                "pending damage survives another CPU render"
            );
            p.uploaded();
            assert!(p.pending_uploads().regions().is_empty());
        }
        let capacity = scratch.capacity();
        let (full, pitch) = p.upload_data(SCREEN, &mut scratch);
        assert_eq!(
            full.as_ptr(),
            p.pixels.as_ptr(),
            "dense/NES upload borrows the framebuffer"
        );
        assert_eq!(pitch, 3200);
        assert_eq!(scratch.capacity(), capacity);
    }
    fn draw(p: &mut Painter, frame: usize) {
        p.clear();
        p.round_rect(Rect(8, 8, 210, 160), 6, WELL);
        p.clip(Some(Rect(24, 24, 150, 100)));
        let x = if frame % 2 == 0 { 32. } else { 140. };
        p.disc_aa(x, 42., 19.5, BLUE);
        p.circle(x, 72., 25., 3.1, AMBER);
        p.stroke_aa(&[(-8., 48.), (x, 82.), (185., 10.)], 3.4, INK2);
        p.text_in(
            Face::Bold,
            12,
            29,
            24,
            if frame % 2 == 0 { "Wg/j" } else { "Áç 42" },
            INK,
        );
        p.stroke(&[(18., 19.), (180., 119.)], 3, BLUE);
        p.triangle_up(152., 134, 31., 21, AMBER);
        p.dashes_aa((18., 105.), 200., false, INK2);
        // Historical dim and restore ignore the caller's clip. Retained
        // replay must preserve that while restricting writes to damage.
        p.dim(Rect(12, 12, 190, 140), 0.75);
        p.flush_region(Rect(16, 16, 64, 48));
        let pixels = p.save(Rect(16, 16, 64, 48));
        p.restore(Rect(132, 112, 64, 48), &pixels);
        p.clip(None);
    }
    #[test]
    fn wide_uploads_avoid_pitch_repacking_and_keep_narrow_damage() {
        let mut p = Painter::new().unwrap();
        assert_eq!(p.pending_upload(), None);
        for (damage, expected) in [
            (Rect(272, 272, 160, 208), Rect(272, 272, 160, 208)),
            (Rect(48, 96, 624, 128), Rect(48, 96, 624, 128)),
            (Rect(48, 96, 640, 128), Rect(0, 96, 800, 128)),
            (Rect(32, 80, 688, 400), Rect(0, 80, 800, 400)),
            (Rect(32, 96, 704, 384), Rect(0, 96, 800, 384)),
            (Rect(16, 96, 768, 384), Rect(0, 96, 800, 384)),
            (Rect(16, 464, 784, 16), Rect(0, 464, 800, 16)),
            (SCREEN, SCREEN),
        ] {
            p.uploaded();
            for (i, b) in p.pixels.iter_mut().enumerate() {
                *b = (i % 251) as u8;
            }
            let mut texture = p.pixels.clone();
            p.retained.pending.mark(damage);
            for y in damage.1..damage.1 + damage.3 {
                for x in damage.0..damage.0 + damage.2 {
                    let i = (y * 800 + x) as usize * 4;
                    p.pixels[i..i + 4].copy_from_slice(&[17, 93, 221, 255]);
                }
            }
            assert_eq!(
                p.retained.pending.bounds(),
                Some(damage),
                "pending damage metadata must not widen"
            );
            let upload = p.pending_upload().unwrap();
            assert_eq!(upload, expected);
            if damage.2 >= 640 {
                assert_eq!(
                    upload.2 as usize * 4,
                    3200,
                    "wide updates must be tightly packed at the existing pitch"
                );
            }
            for y in upload.1..upload.1 + upload.3 {
                let i = (y * 800 + upload.0) as usize * 4;
                let end = i + upload.2 as usize * 4;
                texture[i..end].copy_from_slice(&p.pixels[i..end]);
            }
            assert_eq!(
                texture, p.pixels,
                "independent fullRGBA reconstruction for {damage:?}"
            );
            p.uploaded();
            assert_eq!(p.pending_upload(), None);
        }
    }
    #[test]
    fn retained_clip_alpha_palette_old_new_bounds_and_cumulative_upload_match_immediate() {
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        q.bypass_aa_cache = true;
        let mut texture = vec![0u8; 800 * 480 * 4];
        let mut scratch = Vec::new();
        for (frame, (theme, brightness)) in [
            (Theme::Dark, 100),
            (Theme::Dark, 100),
            (Theme::Dark, 50),
            (Theme::White, 100),
            (Theme::White, 100),
            (Theme::Dark, 100),
        ]
        .into_iter()
        .enumerate()
        {
            p.theme = theme;
            p.brightness = brightness;
            q.theme = theme;
            q.brightness = brightness;
            p.begin_frame(true);
            draw(&mut p, frame);
            p.finish_frame();
            q.begin_frame(false);
            draw(&mut q, frame);
            q.finish_frame();
            assert_eq!(
                p.pixels, q.pixels,
                "clip/alpha/palette/old+new bounds frame{frame}"
            );
            // Two CPU frames occur before acknowledging one successful GPU
            // upload, exactly as pre-event renders can in the device loop.
            if frame % 2 == 1 {
                upload(&p, &mut texture, &mut scratch);
                assert_eq!(texture, p.pixels, "cumulative upload frame{frame}");
                p.uploaded();
            }
        }
        p.force_full_upload();
        assert_eq!(p.pending_upload(), Some(SCREEN));
        p.uploaded();
        p.begin_frame(false);
        draw(&mut p, 0);
        p.finish_frame();
        assert_eq!(p.pending_upload(), Some(SCREEN));
        p.uploaded();
        p.begin_frame(true);
        draw(&mut p, 0);
        p.finish_frame();
        assert_eq!(
            p.pending_upload(),
            Some(SCREEN),
            "direct-frame/NES exit invalidates prior commands"
        );
    }
}
