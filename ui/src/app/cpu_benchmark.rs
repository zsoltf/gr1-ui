//! Opt-in release measurements through the real App/Painter; no SDL or engine.
use super::patch_root::Item;
use super::*;
use crate::audio_graph::Graph;
use serde_json::json;
use sha2::{Digest, Sha256};

fn cpu() -> f64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
}
fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}
fn scenes() -> Vec<String> {
    let mut out = [
        "main-1",
        "main-4",
        "rack-configured",
        "rack-dense",
        "resonate",
        "drift",
        "scatter",
        "filters",
        "breathe",
        "bands",
        "grime",
        "space",
        "capture",
        "matrix-sparse",
        "matrix-parallel",
        "matrix-long",
        "matrix-feedback",
    ]
    .map(str::to_owned)
    .to_vec();
    out.extend((0..crate::numberz::PROGRAM_COUNT).map(|n| format!("numberz-{n:02}")));
    out
}
fn graph(name: &str) -> Graph {
    let mut g = Graph::default();
    g.routes.clear();
    let pair = |g: &mut Graph, s, d| g.replace_pair(s, d, &[(0, 0, 1.), (1, 1, 1.)]);
    match name {
        "matrix-long" => {
            for _ in 0..42 {
                g.add().unwrap();
            }
            let mut s = 0;
            for d in 9..29 {
                pair(&mut g, s, d);
                s = d;
            }
            pair(&mut g, s, 0);
            for d in 29..41 {
                pair(&mut g, 0, d);
                pair(&mut g, d, 0);
            }
        }
        _ => {
            let count = if name == "matrix-parallel" { 8 } else { 2 };
            for _ in 0..count {
                g.add().unwrap();
            }
            pair(&mut g, 0, 1);
            for id in 9..9 + count {
                pair(&mut g, 1, id);
                pair(&mut g, id, 0);
            }
            if name == "matrix-feedback" {
                pair(&mut g, 10, 1);
            }
        }
    }
    g
}
fn setup(name: &str, theme: Theme, brightness: u8) -> Result<App, String> {
    let mut a = App::new();
    a.panel_mode = true;
    a.appearance.theme = theme;
    a.appearance.brightness = brightness;
    a.demo_clock = Some(0.);
    a.playing = true;
    a.enabled = if name == "main-1" {
        [true, false, false, false]
    } else {
        [true; 4]
    };
    a.shared.sound.set("rings_enabled", 1.)?;
    a.shared.motion.set("motion_tides_enabled", 1.)?;
    a.shared.motion.set("motion_marbles_enabled", 1.)?;
    a.shared.post.set("post_streams_enabled", 1.)?;
    a.shared.post.set("post_bands_enabled", 1.)?;
    a.shared.post.set("post_drive_enabled", 1.)?;
    a.shared.post.set("post_delay_enabled", 1.)?;
    a.shared.post.set("post_reverb_enabled", 1.)?;
    a.shared.post.set("post_numberz_enabled", 1.)?;
    if name == "rack-dense" {
        for target in 0..7 {
            for source in 0..8 {
                a.shared.motion.set_depth(
                    target,
                    source,
                    if (target + source) % 2 == 0 {
                        18.
                    } else {
                        -13.
                    },
                )?;
            }
        }
    } else {
        for (target, source, amount) in [(1, 0, 20.), (2, 5, 15.), (4, 4, 20.)] {
            a.shared.motion.set_depth(target, source, amount)?;
        }
    }
    if name.starts_with("main-") {
        for part in 0..4 {
            if a.enabled[part] {
                a.patches[a.parts[part]]
                    .values
                    .insert("sample_mode".into(), 0.);
            }
        }
        a.action(Action::Nav(0));
        return Ok(a);
    }
    a.open_patch_root();
    if name.starts_with("matrix-") {
        a.shared.graph = Some(graph(name));
        a.open_module_page(11);
        a.set_page_focus(Item::AudioNode(if name == "matrix-long" { 26 } else { 9 }));
    } else {
        let module = match name {
            "rack-configured" | "rack-dense" => 0,
            "resonate" => 2,
            "drift" => 3,
            "scatter" => 4,
            "filters" => 1,
            "breathe" => 5,
            "bands" => 6,
            "grime" => 7,
            "space" => 9,
            "capture" => 10,
            n if n.starts_with("numberz-") => 8,
            _ => return Err(format!("Unknown benchmark scene: {name}")),
        };
        if let Some(program) = name.strip_prefix("numberz-") {
            a.shared.post.set(
                crate::numberz::PROGRAM,
                program.parse::<f32>().map_err(|e| e.to_string())?,
            )?;
        }
        a.open_module_page(module);
    }
    Ok(a)
}
fn event(a: &mut App, action: u8, value: u8) {
    a.patch_event(&crate::device::native::PanelEvent {
        action,
        value,
        text: None,
    });
}
fn phase_setup(a: &mut App, scene: &str, phase: &str) -> usize {
    if !scene.starts_with("matrix-") {
        return 1;
    }
    match phase {
        "arm" => {
            a.set_page_focus(Item::AudioOut(1, false));
            event(a, 7, 0);
        }
        "level" | "channel" => {
            let (s, d) = if scene == "matrix-long" {
                (13, 14)
            } else {
                (1, 9)
            };
            a.set_page_focus(Item::AudioConn(s, d));
            event(a, 7, 0);
            if phase == "channel" {
                event(a, 7, 0);
                a.set_page_focus(Item::AudioDetail(2));
                event(a, 7, 0);
                a.set_page_focus(Item::AudioChannel(0, 1));
                event(a, 7, 0);
            }
        }
        _ => {}
    }
    if matches!(phase, "focus" | "arm") {
        let items = a.audio_items();
        a.set_page_focus(items[0]);
        items.len()
    } else {
        1
    }
}
fn input(a: &mut App, scene: &str, phase: &str, frame: usize, span: usize) {
    let t = frame as f32 / 60.;
    a.demo_clock = Some(t);
    a.motion_ui.cv = std::array::from_fn(|n| (t * (1. + n as f32 * 0.13) + n as f32 * 0.7).sin());
    a.motion_ui.triggers = [
        u32::from(frame % 12 < 6) | u32::from(frame % 20 < 10) << 1,
        0,
    ];
    if !scene.starts_with("main-") {
        match phase {
            "focus" | "arm" => event(
                a,
                5,
                if ((frame.saturating_sub(24)) / span.saturating_sub(1).max(1)) % 2 == 0 {
                    1
                } else {
                    255
                },
            ),
            "level" | "channel" => event(a, 5, if frame % 2 == 0 { 1 } else { 255 }),
            "edit" => {
                let id = if scene.starts_with("numberz-") {
                    crate::numberz::CONTROLS[0]
                } else if scene == "breathe" {
                    "post_streams_l_shape"
                } else if scene == "bands" {
                    "post_band1_frequency"
                } else if scene == "grime" {
                    "post_drive"
                } else if scene == "space" {
                    "post_delay_time"
                } else if scene == "drift" {
                    "motion_tides_slope"
                } else if scene == "scatter" {
                    "motion_marbles_bias"
                } else if scene == "filters" {
                    "post_streams_l_shape"
                } else {
                    "rings_structure"
                };
                let index = a.setting_index(id);
                a.set(index, 35. + (frame % 40) as f32);
            }
            "return" if scene.starts_with("matrix-") => {
                if frame % 2 == 0 {
                    let id = if scene == "matrix-long" { 26 } else { 9 };
                    a.set_page_focus(Item::AudioNode(id));
                    event(a, 7, 0);
                } else {
                    event(a, 14, 0);
                }
            }
            _ => {}
        }
    }
}
fn drawn_grains(a: &App, scene: &str) -> [usize; 4] {
    std::array::from_fn(|part| {
        let patch = &a.patches[a.parts[part]];
        let granular = patch.values.get("sample_mode").copied().unwrap_or(0.) == 0.;
        if a.playing
            && a.enabled[part]
            && granular
            && (scene.starts_with("main-") || part == a.part)
        {
            super::performance::demo_grains(
                part,
                patch.params[0] / 100.,
                patch.params[2] / 100.,
                a.macro_seconds(),
            )
            .count()
        } else {
            0
        }
    })
}
fn snapshot(
    a: &App,
    p: &Painter,
    dir: &Path,
    name: &str,
    phase: &str,
    frame: usize,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = format!("{name}-{phase}-{frame:04}");
    std::fs::write(dir.join(format!("{stem}.rgba")), &p.pixels).map_err(|e| e.to_string())?;
    let hits = a
        .hits
        .iter()
        .map(|h| format!("{:?}:{:?}", h.r, h.a))
        .collect::<Vec<_>>();
    let state = json!({"hits":hits,"shared":a.shared.encode(),"page":a.patch_ui.page,"focus":format!("{:?}",a.patch_active()),"instance":a.audio_ui.instance});
    std::fs::write(
        dir.join(format!("{stem}.json")),
        serde_json::to_vec(&state).unwrap(),
    )
    .map_err(|e| e.to_string())
}
pub(super) fn run(args: &[String], mut p: Painter, frames: usize) -> Result<(), String> {
    let selection = value(args, "--benchmark-scene").unwrap_or("main-1");
    if selection == "publication" {
        return publication(args, frames);
    }
    let names = if selection == "all" {
        scenes()
    } else {
        vec![selection.to_owned()]
    };
    let phase = value(args, "--benchmark-phase").unwrap_or("steady");
    if ![
        "steady", "focus", "edit", "arm", "level", "channel", "return",
    ]
    .contains(&phase)
    {
        return Err("Unknown benchmark phase".into());
    }
    let theme = value(args, "--theme")
        .map(Theme::parse)
        .transpose()?
        .unwrap_or(Theme::Dark);
    let brightness = value(args, "--benchmark-brightness")
        .unwrap_or("50")
        .parse::<u8>()
        .map_err(|e| e.to_string())?
        .clamp(0, 100);
    let capture = value(args, "--benchmark-capture").map(Path::new);
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    for scene in names {
        if (scene == "capture" && phase == "edit")
            || (scene.starts_with("main-") && phase != "steady")
            || (!scene.starts_with("matrix-")
                && matches!(phase, "arm" | "level" | "channel" | "return"))
            || (scene.starts_with("matrix-") && phase == "edit")
        {
            continue;
        }
        let setup_at = Instant::now();
        let mut a = setup(&scene, theme, brightness)?;
        a.render(&mut p);
        let preparation = setup_at.elapsed().as_secs_f64() * 1000.;
        let phase_at = Instant::now();
        let span = phase_setup(&mut a, &scene, phase);
        input(&mut a, &scene, "steady", 0, 1);
        a.render(&mut p);
        p.uploaded();
        let phase_entry_ms = phase_at.elapsed().as_secs_f64() * 1000.;
        for n in 1..24 {
            input(&mut a, &scene, "steady", n, 1);
            a.render(&mut p);
            p.uploaded();
        }
        let mut wall = Vec::with_capacity(frames);
        let mut cpus = Vec::with_capacity(frames);
        eprintln!("[cpu-benchmark] scene={scene} phase={phase} warm frames=24; timed App input/render starts");
        let witness = json!({"tab":a.tab,"page":patch_root::PAGES[a.patch_ui.page],"module":a.module_index(),"fx_view":a.fx_ui.view,"instance":a.audio_ui.instance,"parts":a.parts,"enabled_parts":a.enabled.iter().filter(|v|**v).count(),"drawn_demo_grains_per_part":drawn_grains(&a,&scene),"sample_modes":a.parts.map(|slot|a.patches[slot].values.get("sample_mode").copied().unwrap_or(0.)),"motion_routes":a.shared.motion.routes.iter().filter(|r|r.amount!=0.).count(),"graph_nodes":a.shared.graph.as_ref().map_or(0,|g|g.nodes().len()),"graph_routes":a.shared.graph.as_ref().map_or(0,|g|g.routes.len()),"program":a.get(crate::numberz::PROGRAM),"active":format!("{:?}",a.patch_active()),"control_span":span});
        if scene.starts_with("main-") {
            assert_eq!(a.main_rows().len(), if scene == "main-1" { 1 } else { 4 });
        }
        if scene.starts_with("matrix-") {
            assert_eq!(a.patch_ui.page, patch_root::AUDIO_MATRIX);
        }
        if let Some(n) = scene.strip_prefix("numberz-") {
            assert_eq!(a.fx_ui.view, 5);
            assert_eq!(a.get(crate::numberz::PROGRAM), n.parse::<f32>().unwrap());
        }
        let before_visual = format!("{:x}", Sha256::digest(&p.pixels));
        let before_state = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&a.shared.encode()).unwrap())
        );
        let total_at = Instant::now();
        let cpu_at = cpu();
        for n in 0..frames {
            let at = Instant::now();
            let c = cpu();
            input(&mut a, &scene, phase, n + 24, span);
            a.render(&mut p);
            cpus.push((cpu() - c) * 1000.);
            wall.push(at.elapsed().as_secs_f64() * 1000.);
            p.uploaded();
            if let Some(dir) = capture {
                snapshot(&a, &p, dir, &scene, phase, n)?;
            }
        }
        let elapsed = total_at.elapsed().as_secs_f64();
        let seconds = cpu() - cpu_at;
        let after_visual = format!("{:x}", Sha256::digest(&p.pixels));
        let after_state = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&a.shared.encode()).unwrap())
        );
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        let first_frame_wall_ms = wall[0];
        let first_frame_cpu_ms = cpus[0];
        cpus.sort_by(f64::total_cmp);
        wall.sort_by(f64::total_cmp);
        let percentile = |v: &[f64], n: usize| v[(v.len() - 1) * n / 100];
        let (mask_entries, mask_bytes) = p.stroke_mask_memory();
        let mut report = json!({"scene":scene,"phase":phase,"frames":frames,"preparation_ms":preparation,"phase_entry_ms":phase_entry_ms,"first_frame_wall_ms":first_frame_wall_ms,"first_frame_cpu_ms":first_frame_cpu_ms,"cpu_seconds":seconds,"wall_seconds":elapsed,"cpu_ms_per_frame":cpus.iter().sum::<f64>()/frames as f64,"wall_p50_ms":percentile(&wall,50),"wall_p95_ms":percentile(&wall,95),"wall_p99_ms":percentile(&wall,99),"wall_max_ms":wall[wall.len()-1],"cpu_p50_ms":percentile(&cpus,50),"cpu_p95_ms":percentile(&cpus,95),"cpu_p99_ms":percentile(&cpus,99),"peak_rss_native":usage.ru_maxrss,"stroke_mask_entries":mask_entries,"stroke_mask_bytes":mask_bytes,"capture":capture.is_some(),"theme":theme.name(),"brightness":brightness,"validation_only":capture.is_some(),"witness":witness,"visual_before":before_visual,"visual_after":after_visual,"state_before":before_state,"state_after":after_state,"substitution":"desktop demo signals; no Device, SDL, upload, encoding or original engine"});
        if capture.is_some() {
            for key in [
                "cpu_seconds",
                "wall_seconds",
                "cpu_ms_per_frame",
                "wall_p50_ms",
                "wall_p95_ms",
                "wall_p99_ms",
                "wall_max_ms",
                "cpu_p50_ms",
                "cpu_p95_ms",
                "cpu_p99_ms",
            ] {
                report[key] = serde_json::Value::Null;
            }
        }
        println!("{report}");
    }
    Ok(())
}

fn publication(args: &[String], frames: usize) -> Result<(), String> {
    let library = value(args, "--benchmark-library")
        .ok_or("publication benchmark needs the public --benchmark-library")?;
    let phase = value(args, "--benchmark-phase").unwrap_or("unchanged");
    if !["unchanged", "settings", "topology"].contains(&phase) {
        return Err("Publication phase must be unchanged/settings/topology".into());
    }
    let processor = crate::resonator::Processor::load(Path::new(library))?;
    let mut shared = crate::resonator::Shared::default();
    shared.graph = Some(graph("matrix-long"));
    let mut signal = [0f32; 4096];
    let pcm_path = value(args, "--benchmark-pcm");
    let mut pcm = Vec::new();
    let publish = |s: &crate::resonator::Shared| {
        crate::resonator::publish_shared(s.sound, [0.; 7], s.motion.raw([0.; 12]), s.post.raw())
    };
    publish(&shared);
    crate::resonator::publish_graph(&shared)?;
    unsafe {
        processor.input(2048, signal.as_ptr());
    }
    let mut wall = Vec::with_capacity(frames);
    let mut cpus = Vec::with_capacity(frames);
    eprintln!("[cpu-benchmark] publication phase={phase} warmup complete; actual Rust publish_graph begins");
    for n in 0..frames {
        if phase == "settings" {
            shared.sound.set("rings_structure", 35. + (n % 2) as f32)?;
            publish(&shared);
        }
        if phase == "topology" {
            shared.graph.as_mut().unwrap().routes[0].gain = if n % 2 == 0 { 1. } else { 0.75 };
        }
        let at = Instant::now();
        let c = cpu();
        crate::resonator::publish_graph(&shared)?;
        cpus.push((cpu() - c) * 1000.);
        wall.push(at.elapsed().as_secs_f64() * 1000.);
        // The sole Processor consumer acknowledges outside the publication interval.
        if pcm_path.is_some() {
            for i in 0..128 {
                let t = (n * 128 + i) as f32;
                signal[i * 2] = (t * 0.043).sin() * 4096.;
                signal[i * 2 + 1] = (t * 0.071).cos() * 2048.;
            }
            let output = unsafe { processor.input(128, signal.as_ptr()) };
            for sample in unsafe { std::slice::from_raw_parts(output, 256) } {
                pcm.extend_from_slice(&sample.to_le_bytes());
            }
        } else if phase != "unchanged" {
            unsafe {
                processor.input(2048, signal.as_ptr());
            }
        }
    }
    if let Some(path) = pcm_path {
        std::fs::write(path, &pcm).map_err(|e| e.to_string())?;
    }
    cpus.sort_by(f64::total_cmp);
    wall.sort_by(f64::total_cmp);
    println!(
        "{}",
        json!({"scene":"publication","phase":phase,"iterations":frames,"nodes":shared.graph.as_ref().unwrap().nodes().len(),"routes":shared.graph.as_ref().unwrap().routes.len(),"cpu_ms_per_tick":cpus.iter().sum::<f64>()/frames as f64,"wall_p50_ms":wall[(frames-1)*50/100],"wall_p95_ms":wall[(frames-1)*95/100],"wall_p99_ms":wall[(frames-1)*99/100],"wall_max_ms":wall[frames-1],"consumer":"real Rust Processor/public library; silent callback acknowledgement excluded from publication timing"})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn main_busy_fixture_matches_the_renderers_granular_gate() {
        for (scene, parts) in [("main-1", 1), ("main-4", 4)] {
            let a = setup(scene, Theme::Dark, 50).unwrap();
            assert!(a.playing);
            assert_eq!(a.enabled.iter().filter(|v| **v).count(), parts);
            for part in 0..4 {
                if a.enabled[part] {
                    assert_eq!(
                        a.patches[a.parts[part]].values.get("sample_mode"),
                        Some(&0.)
                    );
                }
            }
            assert_eq!(
                drawn_grains(&a, scene).iter().filter(|n| **n > 0).count(),
                parts
            );
        }
    }
}
