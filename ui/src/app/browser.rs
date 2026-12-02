//! Loopback transport for the production CPU renderer and input owners.
//! No SDL/window/audio initialization; App remains the sole state owner.
use super::*;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

const PAGE: &str = include_str!("browser.html");

// Match the seven visible preview sliders' initial positions. This only seeds
// desktop physical reports: it never writes a parameter or loads native code.
fn seed_physical_sliders(app: &mut App) {
    if app.device.is_none() {
        // The preview has no UART consumer. Pause capture while initializing
        // displayed positions, then restore the ordinary current bindings.
        app.assignment_input().configure_section(0, 0, false, 0);
        for physical in super::rack_input::SLIDERS {
            app.assignment_input().pot(physical, physical, 506);
        }
        app.assignment_context();
    }
}

pub(super) fn run(mut app: App, mut painter: Painter, port: u16) -> Result<(), String> {
    seed_physical_sliders(&mut app);
    let listener =
        TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let origin = format!("http://{address}");
    println!("GR-1 silent browser preview: {origin}");
    println!(
        "Production renderer + demo state; no device, desktop window or audio. Ctrl-C to stop."
    );
    for connection in listener.incoming() {
        let mut stream = connection.map_err(|e| e.to_string())?;
        let result = serve(&mut stream, &origin, &mut app, &mut painter);
        if let Err(error) = result {
            // A closed/reloading browser must not discard the current UI state.
            eprintln!("Browser preview: {error}");
        }
    }
    Ok(())
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> Result<(), String> {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n", body.len())
        .and_then(|_| stream.write_all(body)).map_err(|e| e.to_string())
}

fn serve(
    stream: &mut TcpStream,
    origin: &str,
    app: &mut App,
    painter: &mut Painter,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let end = loop {
        let mut buf = [0; 2048];
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("incomplete request".into());
        }
        bytes.extend_from_slice(&buf[..n]);
        if bytes.len() > 16384 {
            return Err("request too large".into());
        }
        if let Some(i) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let header = std::str::from_utf8(&bytes[..end]).map_err(|e| e.to_string())?;
    let mut lines = header.lines();
    let mut request = lines.next().unwrap_or_default().split_whitespace();
    let method = request.next().unwrap_or_default().to_owned();
    let path = request
        .next()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default()
        .to_owned();
    let fields: Vec<_> = lines.filter_map(|l| l.split_once(':')).collect();
    let field = |name: &str| {
        fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    };
    let foreign = field("Host") != origin.strip_prefix("http://")
        || (method == "POST" && field("Origin") != Some(origin));
    let length = field("Content-Length")
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|e| e.to_string())?;
    if length > 4096 {
        return respond(
            stream,
            "413 Content Too Large",
            "text/plain",
            b"Command too large",
        );
    }
    while bytes.len() < end + length {
        let mut buf = [0; 1024];
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("incomplete command".into());
        }
        bytes.extend_from_slice(&buf[..n]);
    }
    // Consume the bounded request body before closing a rejected connection.
    // Closing with unread TCP data can reset even an incomplete HTTP response.
    if foreign {
        return respond(
            stream,
            "403 Forbidden",
            "text/plain",
            b"Use the printed loopback URL",
        );
    }
    if method == "GET" && path == "/" {
        return respond(
            stream,
            "200 OK",
            "text/html; charset=utf-8",
            PAGE.as_bytes(),
        );
    }
    if method == "POST" && path == "/input" {
        let result = serde_json::from_slice::<Value>(&bytes[end..end + length])
            .map_err(|e| e.to_string())
            .and_then(|v| input(app, painter, &v));
        if let Err(error) = result {
            return respond(
                stream,
                "400 Bad Request",
                "text/plain; charset=utf-8",
                error.as_bytes(),
            );
        }
    } else if method != "GET" || !matches!(path.as_str(), "/frame.png" | "/state" | "/texts") {
        return respond(stream, "404 Not Found", "text/plain", b"Not found");
    }
    app.perf_frame();
    app.listing_frame();
    if path == "/texts" {
        // Layout audit: a fresh painter has no cached layers, so every text
        // run of the current screen is drawn and logged.
        let mut fresh = Painter::new()?;
        fresh.theme = painter.theme;
        fresh.brightness = painter.brightness;
        fresh.audit = Some(Vec::new());
        app.render(&mut fresh);
        let body = serde_json::to_vec(&fresh.audit.take().unwrap_or_default())
            .map_err(|e| e.to_string())?;
        app.render(painter);
        return respond(stream, "200 OK", "application/json", &body);
    }
    app.render(painter);
    if path == "/frame.png" {
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 800, 480);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .map_err(|e| e.to_string())?
                .write_image_data(&painter.pixels)
                .map_err(|e| e.to_string())?;
        }
        let result = respond(stream, "200 OK", "image/png", &png);
        if app.files_ui.pending.is_some() {
            // As in the window loop, show the pending-operation frame first.
            app.run_pending();
        }
        return result;
    }
    let state = state(app);
    respond(
        stream,
        "200 OK",
        "application/json",
        state.to_string().as_bytes(),
    )
}

fn state(app: &App) -> Value {
    json!({
        "mode": "silent-demo", "width": 800, "height": 480,
        "context": app.focus_context(), "part": app.part, "editing": app.encoder_editing(),
        "resonate_performance":app.resonate_performance_active(),
        "selection": if app.in_patch_root() && !app.patch_ui.on_strip { Some(match app.patch_active() {
            patch_root::Item::Setting(i) => app.catalog[i].id.clone(),
            item => format!("{item:?}"),
        }) } else { None },
        "selection_order": if app.in_patch_root() { app.page_items(app.patch_ui.page).iter().map(|item| match item {
            patch_root::Item::Setting(i) => app.catalog[*i].id.clone(),
            item => format!("{item:?}"),
        }).collect::<Vec<_>>() } else { vec![] },
        "theme":format!("{:?}",app.appearance.theme), "brightness":app.appearance.brightness,
        "hits": app.hits.iter().map(|h| json!({"rect": [h.r.0,h.r.1,h.r.2,h.r.3], "action": format!("{:?}", h.a)})).collect::<Vec<_>>(),
        "midi": crate::midi::encode(&app.shared.midi), "motion_view":app.motion_ui.view, "armed":app.motion_ui.armed,
        "settings":app.catalog.iter().map(|s|(s.id.clone(),json!(app.value(s)))).collect::<serde_json::Map<_,_>>(),
        "context_controls":app.rack_ui.input.bindings.iter().map(|b|format!("{:?}",b)).collect::<Vec<_>>(),
        "last_panel_forward":app.rack_ui.last_panel_forward,
        "native_pickup":app.assignment_input().pickup().map(|p|json!({"physical":p.pot,"role":p.virtual_pot,"raw":p.raw,"goal":p.goal})),
        "cv":app.motion_ui.cv,"effective":app.motion_ui.effective,"motion":app.shared.motion.encode(),
        "macros":serde_json::from_str::<Value>(&app.patch().macros.encode()).unwrap_or(Value::Null),
        "post_fx": app.shared.post.encode(), "filters_view": app.fx_ui.view,
        "rings": app.catalog.iter().filter(|s| s.id.starts_with("rings_")).map(|s| (s.id.clone(), json!(app.value(s)))).collect::<serde_json::Map<_,_>>()
    })
}

fn panel(app: &mut App, painter: &mut Painter, action: u8, value: u8) {
    app.dispatch_panel_events(
        painter,
        vec![crate::device::native::PanelEvent {
            action,
            value,
            text: None,
        }],
    );
}

fn input(app: &mut App, painter: &mut Painter, v: &Value) -> Result<(), String> {
    let number = |key: &str| {
        v[key]
            .as_i64()
            .ok_or_else(|| format!("Missing integer {key}"))
    };
    let point = || -> Result<(i32, i32), String> {
        Ok((
            number("x")?.clamp(0, 799) as i32,
            number("y")?.clamp(0, 479) as i32,
        ))
    };
    match v["type"].as_str().unwrap_or_default() {
        "gallery" => {
            let screen = v["screen"].as_str().ok_or("Missing screen")?;
            if app.device.is_some() {
                return Err("Gallery is desktop-only".into());
            }
            app.close_overlay();
            app.touch.last = None;
            if app.assignment_input().held() {
                app.assignment_key(Keycode::Escape, true, false, Mod::NOMOD);
            }
            for _ in 0..3 {
                if !app.motion_escape() {
                    break;
                }
            }
            match screen {
                "main-one" | "main-two" | "main-three" | "main-four" | "main-spray"
                | "main-size" | "main-record" | "main-empty" | "main-perf" | "main-resonate" => {
                    let enabled = match screen {
                        "main-two" => [true, true, false, false],
                        "main-three" | "main-record" => [true, true, false, true],
                        "main-four" | "main-spray" | "main-resonate" => [true; 4],
                        _ => [true, false, false, false],
                    };
                    app.action(Action::Nav(0));
                    if screen != "main-empty" {
                        for slot in app.parts {
                            if app.patches[slot].sample.is_empty() {
                                app.patches[slot].sample = app.saved[slot].sample.clone();
                            }
                        }
                    }
                    for (part, &on) in enabled.iter().enumerate() {
                        if app.enabled[part] != on {
                            app.action(Action::PartEnable(part));
                        }
                    }
                    app.action(Action::Part(
                        if matches!(screen, "main-three" | "main-record") {
                            1
                        } else {
                            0
                        },
                    ));
                    app.recording = None;
                    app.observe_sample_state();
                    app.sample_ui.demo_record_started = None;
                    if screen == "main-spray" {
                        app.touched(LiveTarget::Param(2, false));
                    }
                    if screen == "main-size" {
                        app.touched(LiveTarget::Param(1, false));
                    }
                    if screen == "main-record" {
                        app.recording = Some(app.parts[3]);
                        app.observe_sample_state();
                        app.sample_ui.demo_record_started =
                            Some(Instant::now() - Duration::from_secs_f32(4.4));
                    }
                    if screen == "main-empty" {
                        app.patch_mut().sample.clear();
                    }
                    if screen == "main-resonate" {
                        app.assignment_key(Keycode::P, true, false, Mod::NOMOD);
                    }
                    if screen == "main-perf" {
                        app.assignment_key(Keycode::G, true, false, Mod::NOMOD);
                    }
                }
                "rack" | "rack-focus" | "rack-armed" | "rack-turn" | "rings" | "tides"
                | "marbles" => {
                    // "rack" is the Modules bar at Chain; the others are the
                    // Resonate, Drift and Scatter stops, the output ones on
                    // Drift's face.
                    app.open_patch_page(patch_root::AUDIO_MATRIX, None);
                    app.open_modules();
                    match screen {
                        "rack" => {}
                        "rings" => app.open_module_page(2),
                        "marbles" => app.open_module_page(4),
                        _ => app.open_module_page(3),
                    }
                    if screen == "rack-focus" {
                        let items = app.page_items(patch_root::RESONATOR);
                        let now = items.iter().position(|i| *i == app.patch_active()).unwrap();
                        let dest = items
                            .iter()
                            .position(|i| *i == patch_root::Item::MotionSource(0))
                            .unwrap();
                        app.patch_turn(dest as i32 - now as i32);
                    }
                    if matches!(screen, "rack-armed" | "rack-turn") {
                        app.action(Action::PatchItem(patch_root::Item::MotionSource(0)));
                    }
                    if screen == "rack-turn" {
                        app.assignment_key(Keycode::Num1, true, false, Mod::NOMOD);
                    }
                }
                "macros" | "mapping" | "detail" | "macro-lfo" => {
                    app.open_patch_page(patch_root::MACROS, None);
                    for _ in 0..2 {
                        if app.macros_ui.view != macros_ui::View::Overview {
                            app.macros_escape();
                        }
                    }
                    if screen == "detail" {
                        app.action(Action::PatchItem(patch_root::Item::MacroField(1)));
                    }
                    if screen == "macro-lfo" {
                        app.action(Action::PatchItem(patch_root::Item::MacroField(2)));
                    }
                    if screen == "mapping" {
                        app.assignment_key(Keycode::P, true, false, Mod::NOMOD);
                        app.assignment_key(Keycode::Num3, true, false, Mod::NOMOD);
                    }
                }
                "main" | "touch" | "faders" => {
                    app.action(Action::Nav(0));
                    if screen == "touch" {
                        let i = app.setting_index("pitch");
                        app.set(i, app.get("pitch") + 0.01);
                        app.touched(LiveTarget::Setting(i));
                    }
                    if screen == "faders" {
                        app.assignment_key(Keycode::G, true, false, Mod::NOMOD);
                    }
                }
                "record" | "sample" | "capture" => {
                    app.open_sample_root(false);
                    let page = match screen {
                        "record" => sample_root::Page::Record,
                        "sample" => sample_root::Page::Sample,
                        _ => sample_root::Page::Capture,
                    };
                    while app.sample_ui.page != page {
                        app.open_sample_root(true);
                    }
                }
                "performances" | "presets" | "parts" | "files" | "system" => {
                    app.action(Action::OpenMenu(
                        4,
                        match screen {
                            "performances" => 0,
                            "presets" => 1,
                            "parts" => 2,
                            "files" => 3,
                            _ => 4,
                        },
                    ));
                }
                "load" => app.open_browser(overlay::DataKind::Sample),
                "save" => app.open_save_sheet(overlay::DataKind::Patch),
                "name" => {
                    app.open_save_sheet(overlay::DataKind::Patch);
                    app.open_name_editor(overlay::NamePurpose::Sheet);
                }
                "confirm" => {
                    app.open_sample_root(false);
                    app.sample_act(sample_root::Field::Clear);
                }

                "filters" | "play" | "timing" | "shape" | "fx" | "voices" | "keys" | "matrix"
                | "lfo1" | "lfo2" => {
                    let page = match screen {
                        "filters" => patch_root::FILTERS,
                        "play" => patch_root::PLAY,
                        "timing" => patch_root::TIMING,
                        "shape" => patch_root::SHAPE,
                        "fx" => patch_root::FX,
                        "voices" => patch_root::VOICES,
                        "keys" => patch_root::KEYS,
                        "matrix" => patch_root::MATRIX,
                        "lfo1" => patch_root::LFO1,
                        _ => patch_root::LFO1 + 1,
                    };
                    app.open_patch_page(page, None);
                }
                _ => return Err("Unknown gallery screen".into()),
            }
            if let Some(b) = v["brightness"].as_u64() {
                app.appearance.brightness = b.clamp(10, 100) as u8;
            }
        }

        // A raw panel event (the device's GUI-pipe action and value), for
        // buttons the preview has no key for, such as Copy (3).
        "panel" => {
            let action = number("action")?;
            let value = v["value"].as_i64().unwrap_or(0);
            if !(0..=255).contains(&action) || !(0..=255).contains(&value) {
                return Err("Panel action and value must be 0..255".into());
            }
            panel(app, painter, action as u8, value as u8);
        }
        "menu-slider" => {
            let value = number("value")?;
            if !(0..=255).contains(&value) {
                return Err("Menu slider value must be 0..255".into());
            }
            panel(app, painter, 22, value as u8);
        }
        "pot" => {
            app.assignment_context();
            let physical = number("physical")? as i32;
            let role = v["role"].as_i64().unwrap_or(physical as i64) as i32;
            let raw = number("raw")?.clamp(0, 1023) as i32;
            let forward = app.assignment_input().pot(physical, role, raw);
            app.rack_ui.last_panel_forward = Some((physical, role, forward));
            app.poll_assignment();
        }
        "button" => {
            let id = number("id")? as i32;
            app.assignment_input().button(
                id,
                v["down"].as_bool().unwrap_or(true),
                v["shift"].as_bool().unwrap_or(false),
            );
            app.poll_assignment();
        }
        "midi" => {
            let channel = number("channel")?;
            let cc = number("cc")?;
            let value = number("value")?;
            if !(1..=16).contains(&channel)
                || !(0..=127).contains(&cc)
                || !(0..=127).contains(&value)
            {
                return Err("Invalid MIDI preview CC".into());
            }
            app.midi_input()
                .capture(channel as u8 - 1, cc as u8, value as u8);
            app.poll_resonator_midi();
        }
        "pointer" => {
            let (x, y) = point()?;
            match v["phase"].as_str().unwrap_or_default() {
                "down" => app.pointer(x, y, true),
                "move" => app.pointer(x, y, false),
                "up" => app.release_pointer(x, y),
                _ => return Err("Unknown pointer phase".into()),
            }
        }
        "turn" => {
            for _ in 0..number("delta")?.unsigned_abs().min(100) {
                panel(app, painter, 5, if number("delta")? < 0 { 255 } else { 1 });
            }
        }
        "text" => {
            app.name_text(v["text"].as_str().ok_or("Missing text")?);
        }
        "key" => {
            let key = v["key"].as_str().ok_or("Missing key")?;
            let down = v["down"].as_bool().unwrap_or(true);
            if down && key.chars().count() == 1 && app.name_text(key) {
                return Ok(());
            }
            if key == "Left Shift" {
                app.shift = down;
                app.perf_shift_edge();
                return Ok(());
            }
            if let Some(code) = Keycode::from_name(key) {
                let mods = if v["shift"].as_bool() == Some(true) {
                    Mod::LSHIFTMOD
                } else {
                    Mod::NOMOD
                };
                if down && code == Keycode::Escape && mods.intersects(Mod::LSHIFTMOD) {
                    app.exit_to_waveform();
                    return Ok(());
                }
                if app.assignment_key(code, down, v["repeat"].as_bool().unwrap_or(false), mods) {
                    return Ok(());
                }
            }
            if !down {
                return Ok(());
            }
            if key == "Shift+Escape" {
                app.exit_to_waveform();
            } else if key == "Shift+Return" {
                panel(app, painter, 28, 0);
            } else if let Some(events) = app
                .sample_key(key)
                .or_else(|| app.overlay_key(key))
                .or_else(|| app.perf_key(key))
            {
                app.dispatch_panel_events(painter, events);
            } else {
                match key {
                    "F1" => panel(app, painter, 13, 0),
                    "F2" => app.open_sample_root(false),
                    "F3" => app.open_panel_menu(2),
                    "F4" => app.action(Action::Nav(0)),
                    "F5" => panel(app, painter, 1, 0),
                    "F6" => panel(app, painter, 2, 1),
                    "Up" | "Left" => panel(app, painter, 5, 255),
                    "Down" | "Right" => panel(app, painter, 5, 1),
                    "Return" => panel(app, painter, 7, 0),
                    "Escape" => panel(app, painter, 14, 0),
                    _ if key.chars().count() == 1 => {}
                    _ => return Err("Unsupported key".into()),
                }
            }
        }
        _ => return Err("Unknown command".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn largest_bright(p: &Painter) -> usize {
        let linear: [f32; 256] = std::array::from_fn(|n| {
            let x = n as f32 / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        let mut bright = p
            .pixels
            .chunks_exact(4)
            .map(|px| {
                0.2126 * linear[px[0] as usize]
                    + 0.7152 * linear[px[1] as usize]
                    + 0.0722 * linear[px[2] as usize]
                    > 0.20
            })
            .collect::<Vec<_>>();
        let mut largest = 0;
        let mut queue = Vec::new();
        for start in 0..bright.len() {
            if !bright[start] {
                continue;
            }
            bright[start] = false;
            queue.clear();
            queue.push(start);
            let mut at = 0;
            while at < queue.len() {
                let n = queue[at];
                at += 1;
                for next in [
                    if n % 800 > 0 { Some(n - 1) } else { None },
                    if n % 800 < 799 { Some(n + 1) } else { None },
                    n.checked_sub(800),
                    if n + 800 < bright.len() {
                        Some(n + 800)
                    } else {
                        None
                    },
                ]
                .into_iter()
                .flatten()
                {
                    if bright[next] {
                        bright[next] = false;
                        queue.push(next);
                    }
                }
            }
            largest = largest.max(queue.len());
        }
        largest
    }
    #[test]
    fn shift_escape_leaves_every_menu_layer_and_restores_an_unfinished_trigger_edit() {
        let mut painter = Painter::new().unwrap();
        for screen in [
            "rack",
            "rack-armed",
            "rings",
            "tides",
            "marbles",
            "macros",
            "detail",
            "play",
            "timing",
            "shape",
            "fx",
            "voices",
            "keys",
            "matrix",
            "lfo1",
            "record",
            "sample",
            "performances",
            "presets",
            "parts",
            "files",
            "system",
            "load",
            "save",
            "name",
            "confirm",
        ] {
            let mut app = App::new();
            app.panel_mode = true;
            input(
                &mut app,
                &mut painter,
                &json!({"type":"gallery","screen":screen}),
            )
            .unwrap();
            let recording = app.recording;
            app.shift = true;
            panel(&mut app, &mut painter, 14, 0);
            assert_eq!(app.tab, 0, "{screen}");
            assert!(!app.overlay_active() && app.modal.is_none(), "{screen}");
            assert!(
                app.perf.layers.is_empty() && app.page_return.is_empty(),
                "{screen}"
            );
            assert!(
                app.motion_ui.armed.is_none() && app.live.is_none(),
                "{screen}"
            );
            assert_eq!(
                app.recording, recording,
                "leaving a page does not stop capture"
            );
        }
        let mut app = App::new();
        app.panel_mode = true;
        app.open_patch_page(patch_root::RESONATOR, None);
        app.motion_arm(12);
        app.motion_toggle_trigger(12);
        assert_eq!(app.shared.motion.trigger_mask, 1);
        input(
            &mut app,
            &mut painter,
            &json!({"type":"key","key":"Escape","shift":true}),
        )
        .unwrap();
        assert_eq!(app.tab, 0);
        assert_eq!(
            app.shared.motion.trigger_mask, 0,
            "unfinished trigger edit is restored"
        );
    }
    #[test]
    fn all_32_reference_states_render_dark_with_bounded_bright_components() {
        let mut painter = Painter::new().unwrap();
        let screens = [
            "rack",
            "rack-focus",
            "rack-armed",
            "rack-turn",
            "rings",
            "tides",
            "marbles",
            "macros",
            "mapping",
            "detail",
            "faders",
            "play",
            "timing",
            "shape",
            "fx",
            "voices",
            "keys",
            "matrix",
            "lfo1",
            "main",
            "touch",
            "record",
            "sample",
            "performances",
            "presets",
            "parts",
            "files",
            "system",
            "load",
            "save",
            "name",
            "confirm",
        ];
        for screen in screens {
            let mut app = App::new();
            app.panel_mode = true;
            input(
                &mut app,
                &mut painter,
                &json!({"type":"gallery","screen":screen,"brightness":100}),
            )
            .unwrap();
            app.render(&mut painter);
            assert_eq!(painter.theme, Theme::Dark);
            assert_eq!(painter.brightness, 100);
            let largest = largest_bright(&painter);
            assert!(
                largest <= 7680,
                "{screen}: {largest} bright connected pixels"
            );
            match screen {
                "rack-focus" => assert_eq!(app.patch_active(), patch_root::Item::MotionSource(0)),
                "rack-armed" => assert_eq!(app.motion_ui.armed, Some(0)),
                "rack-turn" => assert!(app.motion_ui.route_grab.is_some()),
                "macros" => assert_eq!(app.macros_ui.view, macros_ui::View::Overview),
                "mapping" => {
                    assert!(app.assignment_source().is_some());
                    assert!(app.rack_ui.mapping_target.is_some());
                }
                "detail" => assert_eq!(app.macros_ui.view, macros_ui::View::Routes(0)),
                "faders" => assert_eq!(app.assignment_input().held_button(), crate::panel::PERF),
                _ => {}
            }
        }
    }
    #[test]
    fn displayed_preview_sliders_seed_without_setters_and_first_movement_takes_over() {
        let mut app = App::new();
        app.panel_mode = true;
        app.open_patch_page(patch_root::RESONATOR, None);
        let mut p = Painter::new().unwrap();
        app.render(&mut p);
        let before = app.shared.clone();
        let attack = app.get("attack");
        seed_physical_sliders(&mut app);
        app.poll_assignment();
        assert_eq!(
            app.shared, before,
            "preview initial physical position is not an edit"
        );
        for physical in super::super::rack_input::SLIDERS {
            assert_eq!(app.assignment_input().raw(physical as usize), Some(506));
        }
        input(
            &mut app,
            &mut p,
            &json!({"type":"pot","physical":2,"raw":6}),
        )
        .unwrap();
        assert_eq!(
            app.get("rings_structure"),
            100.,
            "first displayed slider movement reaches the real setter"
        );
        assert_eq!(app.get("attack"), attack);
    }
    #[test]
    fn source_face_header_state_reads_only_its_own_toggle() {
        let mut p = Painter::new().unwrap();
        let mut expected = Painter::new().unwrap();
        for (bank, detail) in [(0, "tides"), (1, "marbles")] {
            // The Rack overview's plates are gone; each face keeps its toggle.
            for screen in [detail] {
                let mut app = App::new();
                app.panel_mode = true;
                input(
                    &mut app,
                    &mut p,
                    &json!({"type":"gallery","screen":screen,"brightness":100}),
                )
                .unwrap();
                let id = if bank == 0 {
                    "motion_tides_enabled"
                } else {
                    "motion_marbles_enabled"
                };
                let i = app.setting_index(id);
                let mut original_hits = None;
                for (step, on) in [false, true, false].into_iter().enumerate() {
                    app.set(i, if on { 1. } else { 0. });
                    app.render(&mut p);
                    let right = if screen == "rack" {
                        if bank == 0 {
                            558
                        } else {
                            770
                        }
                    } else {
                        776
                    };
                    let text = if on {
                        if bank == 0 {
                            "0.20 Hz"
                        } else {
                            "2.00 Hz"
                        }
                    } else {
                        "Off"
                    };
                    let width = p.width_in(Face::Condensed, text, 13).ceil() as i32 + 2;
                    let r = Rect(right - width, 60, width + 1, 20);
                    expected.theme = p.theme;
                    expected.brightness = p.brightness;
                    expected.pixels.clone_from(&p.pixels);
                    expected.rect(r, if screen == "rack" { PLATE } else { BACKGROUND });
                    if screen == "rack" {
                        super::super::rack::led(
                            &mut expected,
                            if bank == 0 { 506. } else { 720. },
                            71.,
                            if on { 1. } else { 0. },
                            super::super::rack::source_color(bank * 4),
                            3.5,
                        );
                    }
                    // Rack plates spell out only Off (the LED shows activity);
                    // detail faces show their own toggle and no second readout.
                    if screen == "rack" && !on {
                        expected.text_right(Face::Condensed, right, 60, 13, text, INK3);
                    }
                    let differences = p
                        .save(r)
                        .iter()
                        .zip(expected.save(r))
                        .filter(|(a, b)| **a != *b)
                        .count();
                    assert_eq!(
                        differences, 0,
                        "{screen} bank{bank} state{on}: literal status and ink role"
                    );
                    let hits = app
                        .hits
                        .iter()
                        .map(|h| ([h.r.0, h.r.1, h.r.2, h.r.3], h.a.clone()))
                        .collect::<Vec<_>>();
                    if let Some(before) = &original_hits {
                        assert_eq!(&hits, before, "status keeps hit rectangles");
                    } else {
                        original_hits = Some(hits);
                    }
                    if let Some(dir) = std::env::var_os("GR1_SOURCE_STATUS_CAPTURE_DIR") {
                        let dir = std::path::PathBuf::from(dir);
                        std::fs::create_dir_all(&dir).unwrap();
                        p.png(&dir.join(format!("{screen}-bank{bank}-{step}.png")))
                            .unwrap();
                    }
                }
            }
        }
    }
    #[test]
    fn dark_text_roles_keep_the_specified_contrast_at_50_percent() {
        let mut p = Painter::new().unwrap();
        p.theme = Theme::Dark;
        p.brightness = 50;
        p.clear();
        let lum = |rgb: [u8; 3]| {
            let v = rgb.map(|v| {
                let n = v as f32 / 255.;
                if n <= 0.04045 {
                    n / 12.92
                } else {
                    ((n + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
        };
        for (n, (role, minimum)) in [(INK, 5.0), (INK2, 3.75), (TIDES, 3.15), (MARBLES, 3.85)]
            .into_iter()
            .enumerate()
        {
            p.text_in(
                Face::Bold,
                20,
                20 + n as i32 * 40,
                16,
                "Readable names and values",
                role,
            );
            let rgb = role.rgb(Theme::Dark, 50);
            assert!(
                p.pixels.chunks_exact(4).any(|pixel| pixel[..3] == rgb),
                "role has actual solid text pixels"
            );
            let pixel = p
                .pixels
                .chunks_exact(4)
                .find(|pixel| pixel[..3] == rgb)
                .unwrap();
            let measured = [pixel[0], pixel[1], pixel[2]];
            let black = [p.pixels[0], p.pixels[1], p.pixels[2]];
            let contrast = (lum(measured) + 0.05) / (lum(black) + 0.05);
            assert!(contrast >= minimum, "role {n}: {contrast}");
        }
    }
    #[test]
    fn gallery_uses_visible_back_targets_when_switching_faces_and_resets_macro_views() {
        let mut app = App::new();
        app.panel_mode = true;
        let mut p = Painter::new().unwrap();
        for (screen, view) in [("rings", 0), ("tides", 1), ("marbles", 2)] {
            input(&mut app, &mut p, &json!({"type":"gallery","screen":screen})).unwrap();
            assert_eq!(app.motion_ui.view, view);
        }
        input(&mut app, &mut p, &json!({"type":"gallery","screen":"rack"})).unwrap();
        assert!(app.on_chain(), "the Modules bar at Chain");
        assert_eq!(app.patch_active(), patch_root::Item::ChainTab);
        for screen in ["detail", "macros", "macro-lfo", "mapping", "macros"] {
            input(&mut app, &mut p, &json!({"type":"gallery","screen":screen})).unwrap();
            match screen {
                "detail" => assert_eq!(app.macros_ui.view, macros_ui::View::Routes(0)),
                "macro-lfo" => assert_eq!(app.macros_ui.view, macros_ui::View::Lfo(0)),
                _ => assert_eq!(app.macros_ui.view, macros_ui::View::Overview),
            }
        }
    }
    #[test]
    fn real_http_input_uses_app_state_and_rejects_foreign_origin() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let origin = format!("http://{address}");
        let server_origin = origin.clone();
        let server = std::thread::spawn(move || {
            let mut app = App::new();
            app.panel_mode = true;
            app.open_patch_page(patch_root::RESONATOR, None);
            app.set_page_focus(patch_root::Item::Setting(
                app.setting_index("rings_enabled"),
            ));
            let mut painter = Painter::new().unwrap();
            app.render(&mut painter);
            for _ in 0..5 {
                let (mut stream, _) = listener.accept().unwrap();
                serve(&mut stream, &server_origin, &mut app, &mut painter).unwrap();
            }
        });
        let request = |method: &str, path: &str, source: &str, body: &str| {
            let mut stream = TcpStream::connect(address).unwrap();
            write!(stream, "{method} {path} HTTP/1.1\r\nHost: {address}\r\nOrigin: {source}\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            let mut response = Vec::new();
            stream.read_to_end(&mut response).unwrap();
            response
        };
        let decode = |response: &[u8]| -> Value {
            let i = response.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
            serde_json::from_slice(&response[i..]).unwrap()
        };
        let initial = decode(&request("GET", "/state", &origin, ""));
        assert_eq!(initial["rings"]["rings_enabled"], 0.);
        let rejected = request(
            "POST",
            "/input",
            "http://another-site.invalid",
            &" ".repeat(4096),
        );
        assert!(rejected.starts_with(b"HTTP/1.1 403"));
        assert_eq!(
            decode(&request("GET", "/state", &origin, ""))["rings"]["rings_enabled"],
            0.
        );
        let changed = decode(&request(
            "POST",
            "/input",
            &origin,
            r#"{"type":"key","key":"Return"}"#,
        ));
        assert_eq!(changed["rings"]["rings_enabled"], 1.);
        let frame = request("GET", "/frame.png", &origin, "");
        assert!(frame.windows(8).any(|b| b == b"\x89PNG\r\n\x1a\n"));
        server.join().unwrap();
    }
    #[test]
    fn main_resonate_slider_frames_match_immediate_after_mode_switches() {
        let mut app = App::new();
        app.demo_clock = Some(0.);
        app.panel_mode = true;
        seed_physical_sliders(&mut app);
        let mut p = Painter::new().unwrap();
        for brightness in [100, 50] {
            for theme in [
                crate::appearance::Theme::Dark,
                crate::appearance::Theme::White,
            ] {
                app.appearance.theme = theme;
                input(
                    &mut app,
                    &mut p,
                    &json!({"type":"gallery","screen":"main-four","brightness":brightness}),
                )
                .unwrap();
                for key in ["P", "G", "P"] {
                    input(&mut app, &mut p, &json!({"type":"key","key":key})).unwrap();
                }
                for (n, physical) in crate::panel::RESONATE_FADERS.into_iter().enumerate() {
                    input(&mut app, &mut p, &json!({"type":"pot","physical":physical,"role":if n < 4 {33+n as i32} else {physical},"raw":100+n as i32*100})).unwrap();
                    // Compare the same transient readout state even when
                    // parallel build/raster work exceeds its real hold time.
                    if let Some((target, _)) = app.touch.last {
                        app.touch.last = Some((target, Instant::now() + Duration::from_secs(300)));
                    }
                    app.render(&mut p);
                    let mut immediate = Painter::new().unwrap();
                    immediate.bypass_aa_cache = true;
                    app.render(&mut immediate);
                    assert!(
                        p.save(Rect(550, 0, 250, 424)) == immediate.save(Rect(550, 0, 250, 424)),
                        "Main Resonate {theme:?} {brightness}% slider {n}"
                    );
                }
            }
        }
    }
    #[test]
    fn retained_gallery_reentry_matches_immediate() {
        let mut app = App::new();
        app.demo_clock = Some(0.);
        app.panel_mode = true;
        app.fixture_strip_columns = Some(vec![(0.4, 0.6); 544]);
        let mut p = Painter::new().unwrap();
        for screen in [
            "main",
            "parts",
            "rack",
            "rack-focus",
            "rack-armed",
            "rack-turn",
            "rings",
            "tides",
            "marbles",
            "macros",
            "mapping",
            "detail",
            "faders",
            "play",
            "timing",
            "shape",
            "fx",
            "voices",
            "keys",
            "matrix",
            "lfo1",
            "touch",
            "record",
            "sample",
            "performances",
            "presets",
            "files",
            "system",
            "load",
            "save",
            "name",
            "confirm",
            "parts",
        ] {
            input(
                &mut app,
                &mut p,
                &json!({"type":"gallery","screen":screen,"brightness":100}),
            )
            .unwrap();
            if screen == "touch" {
                // Compare the same readout state even when parallel raster
                // audits take longer than its real 1.5-second hold.
                let target = app.touch.last.unwrap().0;
                app.touch.last = Some((target, Instant::now() + Duration::from_secs(300)));
            }
            for frame in 0..3 {
                app.render(&mut p);
                let mut q = Painter::new().unwrap();
                q.bypass_aa_cache = true;
                app.render(&mut q);
                if p.pixels != q.pixels {
                    let _ = p.png(std::path::Path::new(
                        "/tmp/gr1-rack/retained-gallery-actual.png",
                    ));
                    let _ = q.png(std::path::Path::new(
                        "/tmp/gr1-rack/retained-gallery-expected.png",
                    ));
                    panic!("retained gallery {screen} frame{frame} differs");
                }
            }
        }
    }
}
