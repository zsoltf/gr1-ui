use super::super::panel_tests::Panel;
use super::*;
fn wait(app: &mut App, predicate: impl Fn(&nes::View) -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        app.nes_frame();
        if predicate(&app.nes_ui.view) {
            return;
        }
        assert!(
            Instant::now() < until,
            "NES deadline: {:?} frames={} paused={} running={} context={}",
            app.nes_ui.view.error,
            app.nes_ui.view.frames,
            app.nes_ui.view.paused,
            app.nes_ui.view.running,
            app.nes_context()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn panel_game_journey_captures_a_real_wav_and_returns_with_patch_bases_intact() {
    let mut p = Panel::new();
    let before = p.app.patch().clone();
    let root = std::env::temp_dir().join(format!("gr1-game-ui-{}", std::process::id()));
    p.app.nes_ui.capture_dir = Some(root.clone());
    p.app.nes_enter().unwrap();
    p.app.assignment_input().button(18, true, false);
    p.app.nes_frame(); // Select built-in ROM
    wait(&mut p.app, |v| v.frames > 3);
    p.app.assignment_input().button(18, false, false);
    p.app.assignment_input().button(12, true, false);
    p.app.nes_frame(); // Save starts capture
    wait(&mut p.app, |v| v.samples > 4000);
    p.app.assignment_input().button(12, false, false);
    p.app.render(&mut p.painter);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        p.painter
            .png(&PathBuf::from(dir).join("nes-recording.png"))
            .unwrap();
    }
    p.events(&[(7, 0)]);
    for _ in 0..40 {
        p.events(&[(5, 1), (5, 255)]);
        p.app.nes_frame();
    }
    p.app.assignment_input().button(15, true, false);
    p.app.nes_frame(); // Load ends capture despite queued musical motion, library
    wait(&mut p.app, |v| v.saved.is_some());
    assert!(!p.app.nes_ui.playing);
    assert!(!p.app.nes_ui.view.recording);
    assert!(p.app.nes_ui.view.saved.as_ref().unwrap().is_file());
    // The C-ABI composition checks the native producer. Here its actual queue
    // moves the real library consumer, including reversed encoder direction.
    p.app.assignment_input().game.encoder.fetch_add(1, Release);
    p.app.nes_frame();
    assert_eq!(p.app.nes_ui.focus, 1);
    p.app.assignment_input().game.encoder.fetch_add(-1, Release);
    p.app.nes_frame();
    assert_eq!(p.app.nes_ui.focus, 0);
    p.app.assignment_input().button(15, false, false);
    p.app.assignment_input().button(23, true, false);
    p.app.nes_frame();
    assert!(!p.app.nes_active());
    p.app.assignment_input().button(23, false, false);
    assert_eq!(p.app.patch().params, before.params);
    assert_eq!(p.app.patch().values, before.values);
    assert_eq!(p.app.patch().routes, before.routes);
    assert_eq!(p.app.patch().macros, before.macros);
    assert_eq!(p.app.patch().sample, before.sample);
    assert_eq!(p.app.patch().name, before.name);
    let saved = p.app.nes_ui.view.saved.clone().unwrap();
    fn choose_use(p: &mut Panel) {
        p.app.nes_enter().unwrap();
        p.app.nes_ui.focus = 1;
        p.app.nes_accept();
        assert!(!p.app.nes_active());
        assert!(matches!(
            p.app.files_ui.layers.last(),
            Some(overlay::Layer::Confirm(_))
        ));
        p.app.render(&mut p.painter);
    }
    choose_use(&mut p);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        p.painter
            .png(&PathBuf::from(dir).join("nes-use-capture.png"))
            .unwrap();
    }
    p.events(&[(14, 0)]); // Cancel keeps the original sample and the take.
    assert_eq!(p.app.patch().sample, before.sample);
    assert!(saved.is_file());
    choose_use(&mut p);
    p.app.performance_slot += 1;
    p.events(&[(5, 1), (7, 0)]);
    assert_eq!(p.app.patch().sample, before.sample);
    assert!(p.app.toast.contains("target patch changed"));
    p.app.performance_slot -= 1;
    choose_use(&mut p);
    let moved = root.join("retained.wav");
    std::fs::rename(&saved, &moved).unwrap();
    p.events(&[(5, 1), (7, 0)]);
    assert_eq!(p.app.patch().sample, before.sample);
    assert!(moved.is_file());
    std::fs::rename(moved, &saved).unwrap();
    choose_use(&mut p);
    p.events(&[(5, 1), (7, 0)]);
    assert_eq!(
        p.app.patch().sample,
        saved.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(p.app.patch().routes, before.routes);
    assert_eq!(p.app.patch().macros, before.macros);
    assert!(saved.is_file());
    p.app.nes_ui.worker.take();
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn sample_button_uses_latest_saved_take_directly_from_playback() {
    let mut p = Panel::new();
    let before = p.app.patch().clone();
    let root = std::env::temp_dir().join(format!("gr1-game-direct-use-{}", std::process::id()));
    p.app.nes_ui.capture_dir = Some(root.clone());
    p.app.nes_enter().unwrap();
    p.app.nes_send(Command::Load(None));
    p.app.nes_ui.playing = true;
    wait(&mut p.app, |v| v.frames > 3);
    for take in 1..=2 {
        p.app.assignment_input().button(12, true, false); // Physical Save.
        p.app.nes_frame();
        wait(&mut p.app, |v| v.recording && v.samples > 4000);
        // Even with an older saved take, Sample must not assign during capture.
        p.app.assignment_input().button(8, true, false);
        p.app.nes_frame();
        assert!(p.app.nes_active());
        assert_eq!(p.app.patch().sample, before.sample);
        p.app.assignment_input().button(12, true, false); // No release event.
        p.app.nes_frame();
        wait(&mut p.app, |v| {
            !v.recording
                && v.saved.as_ref().is_some_and(|f| {
                    f.file_name().unwrap() == format!("NES-{take:05}.wav").as_str()
                })
        });
    }
    let saved = p.app.nes_ui.view.saved.clone().unwrap();
    p.app.render(&mut p.painter);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        p.painter
            .png(&PathBuf::from(dir).join("nes-direct-use.png"))
            .unwrap();
    }
    assert!(p.app.nes_ui.show_help);
    p.app.assignment_input().button(9, true, false); // Patch reports presses only.
    p.app.nes_frame();
    assert!(!p.app.nes_ui.show_help);
    assert!(p.app.nes_active() && p.app.nes_ui.playing);
    p.app.render(&mut p.painter);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        p.painter
            .png(&PathBuf::from(dir).join("nes-game-only.png"))
            .unwrap();
    }
    p.app.assignment_input().button(9, true, false); // No fabricated release.
    p.app.nes_frame();
    assert!(p.app.nes_ui.show_help);
    p.app.assignment_input().button(8, true, false); // Real press-only Sample.
    p.app.nes_frame();
    assert!(!p.app.nes_active());
    assert!(matches!(
        p.app.files_ui.layers.last(),
        Some(overlay::Layer::Confirm(c)) if c.on_verb && c.verb == "OK"
    ));
    assert_eq!(p.app.patch().sample, before.sample); // Confirmation still required.
    p.app.render(&mut p.painter);
    if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
        p.painter
            .png(&PathBuf::from(dir).join("nes-assign-ok.png"))
            .unwrap();
    }
    p.events(&[(7, 0)]); // Select accepts the default OK, without turning.
    assert_eq!(
        p.app.patch().sample,
        saved.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(p.app.patch().macros, before.macros);
    assert!(saved.is_file());
    p.app.nes_ui.worker.take();
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn gamepad_events_combine_with_panel_and_unplug_releases_only_that_source() {
    let mut p = Panel::new();
    p.app.nes_enter().unwrap();
    p.app.nes_ui.playing = true;
    p.app.nes_ui.pads.insert(
        42,
        Pad {
            _controller: None,
            _joystick: None,
            buttons: 0,
            x: 0,
            y: 0,
            hat: 0,
        },
    );
    let controls = p.app.assignment_input().game.clone();
    controls.physical_button(21, true); // LFO 1 DEST Left survives USB unplug
    assert!(p.app.nes_event(&Event::ControllerButtonDown {
        timestamp: 0,
        which: 42,
        button: Button::A
    }));
    assert_eq!(controls.mask(), nes::LEFT | nes::A);
    p.app.nes_event(&Event::ControllerAxisMotion {
        timestamp: 0,
        which: 42,
        axis: Axis::LeftY,
        value: -20000,
    });
    assert_eq!(controls.mask(), nes::LEFT | nes::A | nes::UP);
    p.app.nes_event(&Event::ControllerDeviceRemoved {
        timestamp: 0,
        which: 42,
    });
    assert_eq!(controls.mask(), nes::LEFT);
    controls.physical_button(21, false);
    assert_eq!(controls.mask(), 0);
    p.app.nes_exit();
}
#[test]
fn failed_capture_is_retained_across_exit_and_can_retry_in_the_library() {
    let mut p = Panel::new();
    let root = std::env::temp_dir().join(format!("gr1-game-failed-save-{}", std::process::id()));
    std::fs::write(&root, b"a file blocks the output folder").unwrap();
    p.app.nes_ui.capture_dir = Some(root.clone());
    p.app.nes_enter().unwrap();
    p.app.nes_send(Command::Load(None));
    p.app.nes_ui.playing = true;
    wait(&mut p.app, |v| v.frames > 3);
    p.app.nes_send(Command::Capture);
    wait(&mut p.app, |v| v.samples > 4000);
    p.app.nes_send(Command::Stop);
    wait(&mut p.app, |v| v.pending);
    let samples = p.app.nes_ui.view.samples;
    assert!(p.app.nes_ui.view.saved.is_none());
    assert!(p.app.nes_ui.view.error.is_some());
    let revision = p.app.nes_ui.view.revision;
    p.app.nes_exit();
    wait(&mut p.app, |v| v.revision > revision && !v.saving);
    // This test alone created the blocking file and repairs its own fixture.
    std::fs::remove_file(&root).unwrap();
    std::fs::create_dir(&root).unwrap();
    p.app.nes_enter().unwrap();
    wait(&mut p.app, |v| v.pending);
    assert!(!p.app.nes_ui.playing);
    p.app.nes_command(nes::CAPTURE);
    wait(&mut p.app, |v| v.saved.is_some());
    assert!(!p.app.nes_ui.view.pending);
    let bytes = std::fs::read(p.app.nes_ui.view.saved.as_ref().unwrap()).unwrap();
    assert_eq!(bytes.len(), 44 + samples * 2);
    p.app.nes_exit();
    p.app.nes_ui.worker.take();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn hidden_entry_requires_both_buttons_for_the_whole_hold_and_replays_short_escape_once() {
    let mut p = Panel::new();
    p.app.assignment_input().button(23, true, true);
    p.app.nes_ui.entry = Some(Instant::now() - Duration::from_secs(3));
    p.app.assignment_input().button(11, false, false);
    p.app.nes_frame();
    assert!(!p.app.nes_active());
    assert!(p.app.nes_ui.entry.is_none());
    p.app.assignment_input().button(23, false, false);
    assert_eq!(p.app.assignment_input().take_tap(), Some(23));
    assert_eq!(p.app.assignment_input().take_tap(), None);

    p.app.assignment_input().button(23, true, true);
    p.app.assignment_input().button(23, false, true);
    p.app.nes_ui.entry = Some(Instant::now() - Duration::from_secs(3));
    p.app.nes_frame();
    assert!(!p.app.nes_active());
    assert_eq!(p.app.assignment_input().take_tap(), Some(23));
    assert_eq!(p.app.assignment_input().take_tap(), None);

    p.app.assignment_input().button(23, true, true);
    p.app.nes_ui.entry = Some(Instant::now() - Duration::from_secs(3));
    p.app.nes_frame();
    assert!(p.app.nes_active());
    p.app.nes_command(nes::BACK); // Exit while the original chord remains down.
    for _ in 0..3 {
        p.app.nes_frame();
        assert!(!p.app.nes_active(), "a consumed chord must not reopen NES");
    }
    p.app.assignment_input().button(11, false, false);
    p.app.assignment_input().button(23, false, false);
    assert_eq!(p.app.assignment_input().take_tap(), None);
    p.app.assignment_input().button(23, true, true);
    p.app.nes_ui.entry = Some(Instant::now() - Duration::from_secs(3));
    p.app.nes_frame();
    assert!(
        p.app.nes_active(),
        "a fresh complete chord must still open NES"
    );
    p.app.nes_exit();
    p.app.assignment_input().button(23, false, true);
    assert_eq!(p.app.assignment_input().take_tap(), None);
}

#[test]
fn sound_tool_panel_controls_cancel_pause_and_session_return() {
    let mut p = Panel::new();
    p.app.nes_enter().unwrap();
    p.events(&[(7, 0)]);
    wait(&mut p.app, |v| v.frames > 20);
    assert!(p.app.nes_ui.tool);
    let initial = p.app.nes_ui.sound;
    let button = |p: &mut Panel, id| {
        p.app.assignment_input().button(id, true, false);
        p.app.nes_frame();
        p.app.assignment_input().button(id, false, false);
    };
    let shot = |p: &mut Panel, name: &str| {
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&PathBuf::from(dir).join(format!("sound-{name}.png")))
                .unwrap();
        }
    };
    shot(&mut p, "default");
    // Actual App dispatcher: the encoder changes focus, then grabs/edits/cancels.
    p.events(&[(7, 0), (5, 12)]);
    assert_eq!(p.app.nes_ui.sound.note[0], 69);
    shot(&mut p, "pitch-edit");
    p.events(&[(14, 0)]);
    assert_eq!(p.app.nes_ui.sound, initial);
    assert!(p.app.nes_active());
    p.events(&[(7, 0), (5, 3)]);
    let other = crate::panel::RESONATE_FADERS[1];
    p.app
        .assignment_input()
        .pot(other, other, crate::panel::native_fader_raw(0.8));
    p.app.nes_frame();
    p.events(&[(14, 0)]);
    assert_eq!(p.app.nes_ui.sound.note[0], initial.note[0]);
    assert_eq!(
        p.app.nes_ui.sound.level[1], 12,
        "cancel restores only the grabbed field"
    );
    // Physical input-gate substitute, no native engine loaded here.
    for ch in 0..4 {
        button(&mut p, ch as i32);
        assert_eq!(p.app.nes_ui.sound_channel, ch);
        let count = if ch == 2 {
            0
        } else if ch == 3 {
            2
        } else {
            4
        };
        for wave in 0..count {
            button(&mut p, 4 + wave as i32);
            assert_eq!(p.app.nes_ui.sound.wave[ch], wave as u8);
        }
        let id = crate::panel::RESONATE_FADERS[ch];
        let raw = crate::panel::native_fader_raw(0.8);
        p.app.assignment_input().pot(id, id, raw);
        p.app.nes_frame();
        assert_eq!(p.app.nes_ui.sound.level[ch], if ch == 2 { 1 } else { 12 });
        for (f, raw) in [
            (4, crate::panel::native_fader_raw(0.5)),
            (5, crate::panel::native_fader_raw(0.75)),
        ] {
            let id = crate::panel::RESONATE_FADERS[f];
            p.app.assignment_input().pot(id, id, raw - 1);
            p.app.assignment_input().pot(id, id, raw);
            p.app.nes_frame();
        }
        if ch < 3 {
            assert_eq!(p.app.nes_ui.sound.fine[ch], 25);
        }
        shot(&mut p, &format!("channel-{ch}"));
    }
    // A burst of musical edits must not fill the queue used by Play/Save/Load.
    button(&mut p, 0);
    p.events(&[(7, 0)]);
    for _ in 0..40 {
        p.events(&[(5, 1), (5, 255)]);
        p.app.nes_frame();
    }
    p.events(&[(7, 0)]);
    button(&mut p, 14);
    wait(&mut p.app, |v| v.paused);
    let frames = p.app.nes_ui.view.frames;
    button(&mut p, 0);
    p.events(&[(7, 0), (5, 2), (7, 0)]);
    p.app.nes_frame();
    assert!(p.app.nes_ui.view.paused);
    assert_eq!(p.app.nes_ui.view.frames, frames);
    shot(&mut p, "paused-edit-kept");
    let kept = p.app.nes_ui.sound;
    button(&mut p, 15);
    assert!(!p.app.nes_ui.playing);
    p.events(&[(7, 0)]);
    wait(&mut p.app, |v| v.running && !v.paused && v.frames > 3);
    assert_eq!(p.app.nes_ui.sound, kept);
    p.events(&[(14, 0)]);
    assert!(!p.app.nes_active());
    p.app.nes_enter().unwrap();
    p.events(&[(7, 0)]);
    assert_eq!(p.app.nes_ui.sound, kept);
    p.app.nes_exit();
}

#[test]
fn sound_tool_mapped_controller_and_raw_joystick_have_one_input_owner() {
    let sdl = sdl2::init().unwrap();
    let controllers = sdl.game_controller().unwrap();
    let joysticks = sdl.joystick().unwrap();
    // Real SDL handle ownership, with a virtual pad instead of physical USB.
    let index = unsafe {
        sdl2::sys::SDL_JoystickAttachVirtual(
            sdl2::sys::SDL_JoystickType::SDL_JOYSTICK_TYPE_GAMECONTROLLER,
            6,
            15,
            1,
        )
    };
    assert!(index >= 0, "{}", sdl2::get_error());
    let mut p = Panel::new();
    p.app.nes_ui.controllers = Some(controllers);
    p.app.nes_ui.joysticks = Some(joysticks);
    p.app.nes_add_pad(index as u32);
    let (&which, _) = p
        .app
        .nes_ui
        .pads
        .iter()
        .find(|(_, p)| p._controller.is_some())
        .expect("mapped SDL virtual pad");
    p.app.nes_enter().unwrap();
    p.events(&[(7, 0)]);
    let paired = |p: &mut Panel, button, raw| {
        p.app.nes_event(&Event::ControllerButtonDown {
            timestamp: 0,
            which,
            button,
        });
        p.app.nes_event(&Event::JoyButtonDown {
            timestamp: 0,
            which,
            button_idx: raw,
        });
        p.app.nes_event(&Event::ControllerButtonUp {
            timestamp: 0,
            which,
            button,
        });
        p.app.nes_event(&Event::JoyButtonUp {
            timestamp: 0,
            which,
            button_idx: raw,
        });
    };
    paired(&mut p, Button::A, 0);
    assert!(p.app.nes_ui.sound_grab.is_some(), "one press grabs once");
    let note = p.app.nes_ui.sound.note[0];
    paired(&mut p, Button::DPadUp, 11);
    p.app.nes_event(&Event::JoyHatMotion {
        timestamp: 0,
        which,
        hat_idx: 0,
        state: HatState::Up,
    });
    assert_eq!(
        p.app.nes_ui.sound.note[0],
        note + 1,
        "paired raw direction is ignored"
    );
    paired(&mut p, Button::B, 1);
    assert!(p.app.nes_active(), "B cancels, not cancel then exit");
    assert!(p.app.nes_ui.sound_grab.is_none());
    assert_eq!(p.app.nes_ui.sound.note[0], note);
    p.app.nes_ui.pads.insert(
        9001,
        Pad {
            _controller: None,
            _joystick: None,
            buttons: 0,
            x: 0,
            y: 0,
            hat: 0,
        },
    );
    p.app.nes_event(&Event::JoyButtonDown {
        timestamp: 0,
        which: 9001,
        button_idx: 0,
    });
    assert!(p.app.nes_ui.sound_grab.is_some());
    p.app.nes_event(&Event::JoyHatMotion {
        timestamp: 0,
        which: 9001,
        hat_idx: 0,
        state: HatState::Up,
    });
    assert_eq!(p.app.nes_ui.sound.note[0], note + 1);
    p.app.nes_event(&Event::JoyButtonDown {
        timestamp: 0,
        which: 9001,
        button_idx: 1,
    });
    assert!(p.app.nes_active());
    assert_eq!(p.app.nes_ui.sound.note[0], note);
    p.app.nes_exit();
    p.app.nes_ui.pads.clear();
    assert_eq!(unsafe { sdl2::sys::SDL_JoystickDetachVirtual(index) }, 0);
}

#[test]
fn sound_tool_pitch_endpoints_are_legal_and_readable() {
    let mut p = Panel::new();
    p.app.nes_enter().unwrap();
    p.events(&[(7, 0)]);
    wait(&mut p.app, |v| v.frames > 20);
    p.events(&[(7, 0), (5, 232), (7, 0), (5, 1), (7, 0), (5, 206), (7, 0)]);
    assert_eq!(p.app.nes_ui.sound.note[0], 33);
    assert_eq!(p.app.nes_ui.sound.fine[0], -12);
    for high in [false, true] {
        if high {
            p.events(&[
                (5, 255),
                (7, 0),
                (5, 63),
                (7, 0),
                (5, 1),
                (7, 0),
                (5, 62),
                (7, 0),
            ]);
            assert_eq!(p.app.nes_ui.sound.note[0], 96);
            assert_eq!(p.app.nes_ui.sound.fine[0], 50);
        }
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&PathBuf::from(dir).join(if high {
                    "sound-pitch-high.png"
                } else {
                    "sound-pitch-low.png"
                }))
                .unwrap();
        }
    }
    p.app.nes_exit();
}
