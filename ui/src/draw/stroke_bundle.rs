//! Exact composition of fixed cable strokes; the underlay remains live.
use super::*;

const BUNDLE_BYTES: usize = 20 * 1024 * 1024;
const BUNDLE_VERSIONS: usize = 512;
const CABLE_LEAVES: usize = 128;

#[derive(Debug)]
pub(super) struct Bundle {
    pub bounds: Rect,
    fixed: Vec<(u32, u32)>,
    edges: Vec<(u32, f32, [u8; 3])>,
    alpha: Vec<Rect>,
}
impl PartialEq for Bundle {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
pub(super) enum Layer {
    Mask(Rc<StrokeMask>, [u8; 3]),
    Bundle(Rc<Bundle>),
}
impl Layer {
    fn alpha(&self) -> &[Rect] {
        match self {
            Self::Mask(mask, _) => &mask.alpha,
            Self::Bundle(bundle) => &bundle.alpha,
        }
    }
    fn key(&self) -> LayerKey {
        match self {
            Self::Mask(mask, rgb) => LayerKey::Mask(mask.clone(), *rgb),
            Self::Bundle(bundle) => LayerKey::Bundle(Rc::downgrade(bundle)),
        }
    }
}
enum LayerKey {
    Mask(Rc<StrokeMask>, [u8; 3]),
    // A parent retains identity, not the child's pixel allocation after eviction.
    Bundle(std::rc::Weak<Bundle>),
}
impl PartialEq for LayerKey {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Mask(a, ac), Self::Mask(b, bc)) => Rc::ptr_eq(a, b) && ac == bc,
            (Self::Bundle(a), Self::Bundle(b)) => a.ptr_eq(b),
            _ => false,
        }
    }
}
pub(super) struct Version {
    clip: Rect,
    strokes: Vec<LayerKey>,
    bundle: Rc<Bundle>,
    key: Option<Key>,
}
#[derive(PartialEq)]
pub(super) struct Key {
    slot: &'static str,
    clip: Rect,
    theme: Theme,
    brightness: u8,
    geometry: Vec<u32>,
}
impl Key {
    pub(super) fn new(p: &Painter, slot: &'static str, geometry: Vec<u32>) -> Self {
        Self {
            slot,
            clip: p.clip.intersection(Rect(0, 0, 800, 480)),
            theme: p.theme,
            brightness: p.brightness,
            geometry,
        }
    }
}
impl Version {
    fn bytes(&self) -> usize {
        self.strokes.capacity() * std::mem::size_of::<LayerKey>()
            + self.bundle.fixed.capacity() * 8
            + self.bundle.edges.capacity() * std::mem::size_of::<(u32, f32, [u8; 3])>()
            + self.bundle.alpha.capacity() * std::mem::size_of::<Rect>()
            + self.key.as_ref().map_or(0, |k| k.geometry.capacity() * 4)
    }
}
fn blend(pixel: &mut [u8; 3], a: f32, rgb: [u8; 3]) {
    if a == 1. {
        *pixel = rgb;
    } else {
        for (p, c) in pixel.iter_mut().zip(rgb) {
            *p = (*p as f32 * (1. - a) + c as f32 * a).round() as u8;
        }
    }
}
impl Painter {
    fn evict_bundle_version(&mut self) {
        // Screen views protect first focus. Wires are cheap to compose again.
        let oldest = self
            .stroke_bundles
            .iter()
            .position(|v| v.key.as_ref().is_some_and(|k| k.slot == "rack-wire"))
            .unwrap_or(0);
        self.stroke_bundles.remove(oldest);
    }
    #[cfg(test)]
    pub(crate) fn bundle_cache_usage(&self) -> (usize, usize) {
        (
            self.stroke_bundles.len(),
            self.stroke_bundles.iter().map(Version::bytes).sum(),
        )
    }
    pub(super) fn keyed_bundle(&mut self, key: &Key) -> Option<Rc<Bundle>> {
        let i = self
            .stroke_bundles
            .iter()
            .rposition(|v| v.key.as_ref() == Some(key))?;
        let version = self.stroke_bundles.remove(i);
        let bundle = version.bundle.clone();
        self.stroke_bundles.push(version);
        Some(bundle)
    }
    pub(super) fn remember_bundle_key(&mut self, bundle: &Rc<Bundle>, key: Key) {
        if let Some(version) = self
            .stroke_bundles
            .iter_mut()
            .rev()
            .find(|v| Rc::ptr_eq(&v.bundle, bundle))
        {
            version.key = Some(key);
        }
        while self
            .stroke_bundles
            .iter()
            .filter(|v| v.key.as_ref().is_some_and(|k| k.slot == "rack-wire"))
            .count()
            > CABLE_LEAVES
        {
            let oldest = self
                .stroke_bundles
                .iter()
                .position(|v| v.key.as_ref().is_some_and(|k| k.slot == "rack-wire"))
                .unwrap();
            self.stroke_bundles.remove(oldest);
        }
        while !self.stroke_bundles.is_empty()
            && self
                .stroke_bundles
                .iter()
                .map(Version::bytes)
                .sum::<usize>()
                > BUNDLE_BYTES
        {
            self.evict_bundle_version();
        }
    }
    pub(super) fn bundle_shape(&mut self, op: Op) -> (Rc<StrokeMask>, Color) {
        let (key, bounds, color) = match &op {
            Op::DiscAa(x, y, r, c) => (
                vec![0, x.to_bits(), y.to_bits(), r.to_bits()],
                points_bounds(&[(*x, *y)], r + 2.),
                *c,
            ),
            Op::Arc(x, y, r, a, b, w, c) => (
                vec![
                    1,
                    x.to_bits(),
                    y.to_bits(),
                    r.to_bits(),
                    a.to_bits(),
                    b.to_bits(),
                    w.to_bits(),
                ],
                points_bounds(&[(*x, *y)], r + w / 2. + 2.),
                *c,
            ),
            _ => unreachable!(),
        };
        if let Some(mask) = self.shape_masks.get(&key) {
            return (mask.clone(), color.color());
        }
        let mut mask = StrokeMask {
            bounds,
            opaque: vec![],
            edges: vec![],
            alpha: vec![],
        };
        let clip = self.clip;
        self.clip = Rect(0, 0, 800, 480);
        match op {
            Op::DiscAa(x, y, r, c) => {
                self.disc_aa_pixels::<false, false, true>(x, y, r, c.color(), Some(&mut mask))
            }
            Op::Arc(x, y, r, a, b, w, c) => {
                self.arc_pixels::<false, true>(x, y, r, a, b, w, c.color(), Some(&mut mask))
            }
            _ => unreachable!(),
        }
        self.clip = clip;
        let bytes = StrokeMask::bytes;
        if self.shape_masks.len() >= 512
            || self.shape_masks.values().map(|m| bytes(m)).sum::<usize>() + bytes(&mask)
                > 1024 * 1024
        {
            self.shape_masks.clear();
        }
        let mask = Rc::new(mask);
        self.shape_masks.insert(key, mask.clone());
        (mask, color.color())
    }
    pub(super) fn prepare_stroke_bundle(
        &mut self,
        strokes: Vec<Layer>,
        clip: Rect,
        bounds: Rect,
    ) -> Rc<Bundle> {
        #[cfg(test)]
        let _profile = crate::draw::tests::measure(self, 25);
        let keys: Vec<_> = strokes.iter().map(Layer::key).collect();
        if let Some(i) = self
            .stroke_bundles
            .iter()
            .rposition(|v| v.clip == clip && v.strokes == keys)
        {
            let version = self.stroke_bundles.remove(i);
            let bundle = version.bundle.clone();
            self.stroke_bundles.push(version);
            return bundle;
        }
        #[cfg(test)]
        let _build_profile = crate::draw::tests::measure(self, 26);
        // The bundle is only replayed inside its recorded bounds/clip. Keep
        // screen-width rows so mask indices need just one subtraction, while
        // avoiding full-screen allocation for the narrow cable band. Packing
        // scans only the actual bounds, including narrow knob compositions.
        let rows = bounds.intersection(Rect(0, 0, 800, 480));
        let origin = rows.1 as usize * 800;
        let length = rows.3 as usize * 800;
        let window = rows;
        let mut last_opaque = vec![u16::MAX; length];
        // A fully covered stroke makes that pixel independent of its underlay.
        // Only later fractional samples contribute; preserve their exact order.
        let mut pixels = vec![[0u8; 3]; length];
        // Row interval differences union constant alpha writes without filling
        // the same wide cable boxes for every overlapping segment.
        let mut alpha = vec![0i32; rows.3 as usize * 801];
        #[cfg(test)]
        let opaque_profile = crate::draw::tests::measure(self, 28);
        #[cfg(test)]
        let alpha_profile = crate::draw::tests::measure(self, 32);
        for layer in &strokes {
            for r in layer.alpha() {
                let r = r.intersection(window);
                for y in r.1..r.1 + r.3 {
                    let start = (y - rows.1) as usize * 801 + r.0 as usize;
                    alpha[start] += 1;
                    alpha[start + r.2 as usize] -= 1;
                }
            }
        }
        #[cfg(test)]
        drop(alpha_profile);
        #[cfg(test)]
        let index_profile = crate::draw::tests::measure(self, 33);
        for (n, layer) in strokes.iter().enumerate() {
            match layer {
                Layer::Mask(mask, _) => {
                    for &index in &mask.opaque {
                        let local = (index as usize).wrapping_sub(origin);
                        if local < length {
                            last_opaque[local] = n as u16;
                        }
                    }
                }
                Layer::Bundle(bundle) => {
                    for &(index, rgba) in &bundle.fixed {
                        let local = (index as usize).wrapping_sub(origin);
                        if local < length {
                            last_opaque[local] = n as u16;
                            let [r, g, b, _] = rgba.to_ne_bytes();
                            pixels[local] = [r, g, b];
                        }
                    }
                }
            }
        }
        #[cfg(test)]
        drop(index_profile);
        #[cfg(test)]
        drop(opaque_profile);
        #[cfg(test)]
        let blend_profile = crate::draw::tests::measure(self, 29);
        #[cfg(test)]
        let colors_profile = crate::draw::tests::measure(self, 34);
        // Resolve each final opaque colour once, instead of revisiting every
        // covered sample in every overlapping stroke during the blend pass.
        for y in 0..rows.3 as usize {
            for x in rows.0 as usize..(rows.0 + rows.2) as usize {
                let i = y * 800 + x;
                if last_opaque[i] != u16::MAX {
                    if let Layer::Mask(_, rgb) = &strokes[last_opaque[i] as usize] {
                        pixels[i] = *rgb;
                    }
                }
            }
        }
        #[cfg(test)]
        drop(colors_profile);
        let mut edges = Vec::new();
        for (n, layer) in strokes.iter().enumerate() {
            let mut sample = |index: u32, a: f32, rgb: [u8; 3]| {
                let local = (index as usize).wrapping_sub(origin);
                let Some(&last) = last_opaque.get(local) else {
                    return;
                };
                if last == u16::MAX {
                    edges.push((index, a, rgb));
                } else if n > last as usize {
                    blend(&mut pixels[local], a, rgb);
                }
            };
            match layer {
                Layer::Mask(mask, rgb) => {
                    for &(index, a) in &mask.edges {
                        sample(index, a, *rgb);
                    }
                }
                Layer::Bundle(bundle) => {
                    for &(index, a, rgb) in &bundle.edges {
                        sample(index, a, rgb);
                    }
                }
            }
        }
        #[cfg(test)]
        drop(blend_profile);
        #[cfg(test)]
        let pack_profile = crate::draw::tests::measure(self, 30);
        #[cfg(test)]
        let fixed_profile = crate::draw::tests::measure(self, 35);
        let mut fixed = Vec::new();
        for y in 0..rows.3 as usize {
            for x in rows.0 as usize..(rows.0 + rows.2) as usize {
                let i = y * 800 + x;
                if last_opaque[i] != u16::MAX {
                    let c = pixels[i];
                    fixed.push((
                        (i + origin) as u32,
                        u32::from_ne_bytes([c[0], c[1], c[2], 255]),
                    ));
                }
            }
        }
        #[cfg(test)]
        drop(fixed_profile);
        #[cfg(test)]
        let alpha_pack_profile = crate::draw::tests::measure(self, 36);
        let mut spans = Vec::new();
        for y in 0..rows.3 as usize {
            let mut count = 0;
            let mut start = 0;
            for x in rows.0 as usize..=(rows.0 + rows.2) as usize {
                let previous = count;
                count += alpha[y * 801 + x];
                if previous == 0 && count > 0 {
                    start = x;
                } else if previous > 0 && count == 0 {
                    spans.push(Rect(start as i32, rows.1 + y as i32, (x - start) as i32, 1));
                }
            }
            debug_assert_eq!(count, 0);
        }
        #[cfg(test)]
        drop(alpha_pack_profile);
        let bundle = Rc::new(Bundle {
            bounds,
            fixed,
            edges,
            alpha: spans,
        });
        #[cfg(test)]
        drop(pack_profile);
        let version = Version {
            clip,
            strokes: keys,
            bundle: bundle.clone(),
            key: None,
        };
        if version.bytes() > BUNDLE_BYTES {
            return bundle;
        }
        while !self.stroke_bundles.is_empty()
            && (self.stroke_bundles.len() >= BUNDLE_VERSIONS
                || self
                    .stroke_bundles
                    .iter()
                    .map(Version::bytes)
                    .sum::<usize>()
                    + version.bytes()
                    > BUNDLE_BYTES)
        {
            self.evict_bundle_version();
        }
        self.stroke_bundles.push(version);
        bundle
    }
    pub(super) fn paint_stroke_bundle(&mut self, bundle: &Bundle) {
        #[cfg(test)]
        let _profile = crate::draw::tests::measure(self, 27);
        let clip = self.clip.intersection(Rect(0, 0, 800, 480));
        if self.clip_opaque {
            #[cfg(test)]
            {
                self.skipped_alpha_regions += 1;
            }
        } else {
            for r in &bundle.alpha {
                let r = r.intersection(clip);
                for y in r.1..r.1 + r.3 {
                    let start = (y as usize * 800 + r.0 as usize) * 4;
                    for p in self.pixels[start..start + r.2 as usize * 4].chunks_exact_mut(4) {
                        p[3] = 255;
                    }
                }
            }
        }
        let mut paint_fixed = |index: u32, rgba: u32| {
            let i = index as usize * 4;
            self.pixels[i..i + 4].copy_from_slice(&rgba.to_ne_bytes());
        };
        let visible = bundle.bounds.intersection(clip);
        if visible == bundle.bounds {
            for &(index, rgba) in &bundle.fixed {
                paint_fixed(index, rgba);
            }
        } else {
            // Packing retains unique opaque pixels in screen-index order and
            // inside bounds. Skip directly to each visible row segment rather
            // than scanning every pixel for each dirty-region replay.
            let mut remaining = bundle.fixed.as_slice();
            for y in visible.1..visible.1 + visible.3 {
                let start = (y * 800 + visible.0) as u32;
                let end = start + visible.2 as u32;
                let skip = remaining.partition_point(|(index, _)| *index < start);
                remaining = &remaining[skip..];
                let count = remaining.partition_point(|(index, _)| *index < end);
                for &(index, rgba) in &remaining[..count] {
                    paint_fixed(index, rgba);
                }
                remaining = &remaining[count..];
            }
        }
        for &(index, a, rgb) in &bundle.edges {
            let x = (index % 800) as i32;
            let y = (index / 800) as i32;
            if clip.contains(x, y) {
                let i = index as usize * 4;
                let mut pixel = [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]];
                blend(&mut pixel, a, rgb);
                self.pixels[i..i + 3].copy_from_slice(&pixel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_compositions_keep_exact_overlaps_and_release_evicted_children() {
        fn child_a(p: &mut Painter) {
            p.cached_stroke_aa(&[(11.25, 10.5), (90.75, 77.25)], 6.8, BACKGROUND);
            p.cached_stroke_aa(&[(11.25, 10.5), (90.75, 77.25)], 3.6, AMBER);
            p.disc_aa(45.5, 40.25, 8.3, BLUE);
        }
        fn child_b(p: &mut Painter) {
            p.arc(48.5, 42.25, 29., 17., 281., 2.8, BLUE);
            p.cached_stroke_aa(&[(8.25, 75.5), (94.5, 12.25)], 1.3, INK);
        }
        fn draw(p: &mut Painter, nested: bool) {
            let body = |p: &mut Painter| {
                p.disc_aa(37.25, 31.5, 19.2, TRACK);
                if nested {
                    p.keyed_stroke_bundle("nested-a", vec![], child_a);
                } else {
                    child_a(p);
                }
                p.cached_stroke_aa(&[(8., 44.), (98., 44.)], 1.7, BLUE);
                if nested {
                    p.keyed_stroke_bundle("nested-b", vec![], child_b);
                } else {
                    child_b(p);
                }
                p.disc_aa(53.75, 44.25, 2.7, AMBER);
            };
            if nested {
                p.stroke_bundle(body);
            } else {
                body(p);
            }
        }
        for theme in [Theme::Dark, Theme::White] {
            for clip in [Rect(0, 0, 800, 480), Rect(22, 17, 41, 49)] {
                let mut p = Painter::new().unwrap();
                let mut q = Painter::new().unwrap();
                q.bypass_aa_cache = true;
                for painter in [&mut p, &mut q] {
                    painter.theme = theme;
                    painter.brightness = 57;
                    painter.clip(Some(clip));
                    for (i, byte) in painter.pixels.iter_mut().enumerate() {
                        *byte = (i % 251) as u8;
                    }
                }
                p.begin_frame(true);
                draw(&mut p, true);
                let child = Rc::downgrade(
                    &p.stroke_bundles
                        .iter()
                        .find(|v| v.key.as_ref().is_some_and(|k| k.slot == "nested-a"))
                        .unwrap()
                        .bundle,
                );
                p.stroke_bundles
                    .retain(|v| !v.key.as_ref().is_some_and(|k| k.slot == "nested-a"));
                assert!(
                    child.upgrade().is_none(),
                    "parent pins evicted child pixels"
                );
                assert!(
                    p.stroke_bundles.iter().any(|v| v.key.is_none()),
                    "parent remains cached"
                );
                p.finish_frame();
                draw(&mut q, false);
                assert_eq!(p.pixels, q.pixels, "nested RGBA {theme:?} {clip:?}");
            }
        }
    }
    #[test]
    fn separated_coverage_keeps_unique_pixels_and_exact_intersections() {
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        let draw = |p: &mut Painter| {
            scene(p);
            for width in [0.3, 1., 3.6, 6.8] {
                p.cached_stroke_aa(
                    &[(10., 10.), (80., 80.), (80., 80.), (10., 80.), (80., 10.)],
                    width,
                    BLUE,
                );
            }
            for radius in [0., 0.3, 2.5, 11.] {
                p.disc_aa(40.25, 40.5, radius, AMBER);
                p.arc(40.25, 40.5, radius, 287., 13., 3.6, BLUE);
            }
        };
        for theme in [Theme::Dark, Theme::White] {
            for clip in [Rect(0, 0, 800, 480), Rect(22, 17, 41, 49)] {
                for painter in [&mut p, &mut q] {
                    painter.theme = theme;
                    painter.brightness = 57;
                    for (i, b) in painter.pixels.iter_mut().enumerate() {
                        *b = (i % 251) as u8;
                    }
                    painter.begin_frame(false);
                    painter.clip(Some(clip));
                }
                p.begin_frame(true);
                p.stroke_bundle(draw);
                p.finish_frame();
                draw(&mut q);
                assert_eq!(p.pixels, q.pixels, "{theme:?} {clip:?}");
                for mask in p.stroke_masks.values().chain(p.shape_masks.values()) {
                    let mut seen = std::collections::HashSet::new();
                    for &index in &mask.opaque {
                        assert!(seen.insert(index), "duplicate opaque pixel");
                    }
                    for &(index, a) in &mask.edges {
                        assert!(a > 0. && a < 1.);
                        assert!(seen.insert(index), "overlapping coverage categories");
                    }
                }
            }
        }
    }
    fn scene(p: &mut Painter) {
        p.cached_stroke_aa(
            &[(-12., 20.), (24., 8.), (83., 63.), (120., 30.)],
            6.8,
            BACKGROUND,
        );
        p.cached_stroke_aa(
            &[(-12., 20.), (24., 8.), (83., 63.), (120., 30.)],
            4.4,
            BLUE,
        );
        p.cached_stroke_aa(&[(4., 49.), (70., 12.), (124., 50.)], 3.6, AMBER);
        p.cached_stroke_aa(&[(3., 3.), (110., 70.)], 0.3, INK);
        p.disc_aa(20.5, 25.25, 7., AMBER);
        p.circle(20.5, 25.25, 7., 1.6, BLUE);
        p.disc_aa(20.5, 25.25, 3.4, INK);
    }
    #[test]
    fn keyed_cables_reuse_geometry_over_live_underlays_and_palette_changes() {
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        let draws = std::cell::Cell::new(0);
        for (frame, (theme, brightness, clip, version, expected_draws)) in [
            (Theme::Dark, 50, Rect(0, 0, 800, 480), 0, 1),
            (Theme::Dark, 50, Rect(0, 0, 800, 480), 0, 1),
            (Theme::Dark, 100, Rect(0, 0, 800, 480), 0, 2),
            (Theme::White, 100, Rect(0, 0, 800, 480), 0, 3),
            (Theme::White, 100, Rect(10, 15, 50, 29), 0, 4),
            (Theme::White, 100, Rect(0, 0, 800, 480), 1, 5),
            (Theme::Dark, 50, Rect(0, 0, 800, 480), 0, 5),
        ]
        .into_iter()
        .enumerate()
        {
            for painter in [&mut p, &mut q] {
                painter.theme = theme;
                painter.brightness = brightness;
                for (i, b) in painter.pixels.iter_mut().enumerate() {
                    *b = ((i + frame * 97) % 251) as u8;
                }
                painter.begin_frame(false);
                painter.clip(Some(clip));
            }
            let draw = |p: &mut Painter| {
                scene(p);
                if version == 1 {
                    p.cached_stroke_aa(&[(10., 30.), (100., 70.)], 3., BLUE);
                }
            };
            p.begin_frame(true);
            p.keyed_stroke_bundle("cables", vec![version], |p| {
                draws.set(draws.get() + 1);
                draw(p);
            });
            p.finish_frame();
            draw(&mut q);
            assert_eq!(
                draws.get(),
                expected_draws,
                "geometry preparation frame{frame}"
            );
            assert_eq!(p.pixels, q.pixels, "RGBA frame{frame}");
            assert!(p.stroke_bundles.iter().map(Version::bytes).sum::<usize>() <= BUNDLE_BYTES);
        }
    }
    #[test]
    fn composed_cables_match_ordered_strokes_over_changed_underlays_and_clips() {
        let mut p = Painter::new().unwrap();
        let mut q = Painter::new().unwrap();
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                for (frame, clip) in [
                    Rect(0, 0, 800, 480),
                    Rect(10, 15, 50, 29),
                    Rect(0, 0, 800, 480),
                ]
                .into_iter()
                .enumerate()
                {
                    for painter in [&mut p, &mut q] {
                        painter.theme = theme;
                        painter.brightness = brightness;
                        for (i, b) in painter.pixels.iter_mut().enumerate() {
                            *b = ((i + frame * 97) % 251) as u8;
                        }
                        painter.begin_frame(false);
                        painter.clip(Some(clip));
                    }
                    let before = p.pixels.clone();
                    p.begin_frame(true);
                    p.stroke_bundle(scene);
                    assert_eq!(p.pixels, before, "preparation changes no underlay");
                    p.finish_frame();
                    scene(&mut q);
                    assert_eq!(
                        p.pixels, q.pixels,
                        "{theme:?} brightness{brightness} frame{frame}"
                    );
                    assert!(p.stroke_bundles.len() <= 64);
                    assert!(
                        p.stroke_bundles.iter().map(Version::bytes).sum::<usize>() <= BUNDLE_BYTES
                    );
                }
            }
        }
    }
}
