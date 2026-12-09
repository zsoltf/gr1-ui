//! The only native-call owner. Vendor workers retain both library and IPC until exit.
use super::{abi::Ipc, storage::Result};
use libloading::Library;
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, CString},
    fs::{self, File, OpenOptions},
    io::Read,
    marker::PhantomData,
    mem::ManuallyDrop,
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, OpenOptionsExt},
    },
    path::Path,
    ptr::NonNull,
    rc::Rc,
};

pub const ENGINE_SHA: &str = "3dbdc64487b33a28eaf55f12fe66d4184d64c85c6d88c1b18d80a93ed42bc682";
macro_rules! api {
    ($($name:ident ($($arg:ty),*) $(-> $ret:ty)?;)+) => {
        #[allow(dead_code)]
        pub struct Api { $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)+ }
        impl Api {
            unsafe fn load(lib:&Library)->Result<Self>{Ok(Self{
                $($name:*lib.get(concat!(stringify!($name),"\0").as_bytes()).map_err(|e|e.to_string())?,)+
            })}
        }
    }
}
// Shapes are recovered for the pinned binary, not ctypes' default return types.
api! {
    libgr_create(); ipc_init(*mut Ipc); phui_init(); gr_init_synthesis()->i32;
    libgr_start_synthesis(); start_audio(); gr_mute_sound(); gr_unmute_sound(); gr_all_notes_off();
    gr_visual_updates_off(); gr_visual_updates_on(); gr_set_monotimbral();
    gr_patch2ipc(); gr_ipc2patch(); gr_multitimbral_ipc2engine(); gr_get_patchnum()->i32;
    gr_set_preset(i32); gr_backup_patch(i32); gr_backup_mt_preset(i32); gr_duplicate_sample();
    gr_load_sample(*const c_char,i32,i32)->i32; gr_save_sample(*const c_char,i32)->i32;
    gr_save_empty_sample(*const c_char)->i32; gr_get_samplelength(i32)->i32;
    gr_load_temp_sample(*const c_char)->i32; gr_enable_preview(); gr_disable_preview();
    gr_set_preset_name(i32,*const c_char); gr_set_sample_name(i32,*const c_char);
    gr_copy_patch(i32,i32); gr_copy_sample(i32,i32); gr_copy_template(i32,i32);
    gr_init_current_sample(f32,i32); gr_clear_sample_dirty();
    gr_set_sampling_enabled(i32)->i32; gr_enable_rec_to_patch(i32); gr_is_recording()->i32;
    gr_is_part_recording()->i32; gr_get_recpos()->f32;
    gr_set_modmatrix_entry_float(i32,i32,f32);
    gr_get_matrix_conf()->i32;
    gr_set_lfo(u32,u32,u32,f32,f32);
    gr_calc_stencil(i32,i32,i32,i32,*mut f32);
    gr_calc_stencil_rec(i32,i32,i32,i32,*mut f32,f32);
    gr_get_part_patchnum(i32)->i32;
    gr_get_grain_positions(i32,*mut f32,*mut f32,*mut i32);
    parts_get_scan_array(*mut f32); parts_get_pos_array(*mut f32); parts_get_spray_array(*mut f32);
    gr_fetch_grainwin(*mut f32); gr_get_lfo_speeds(*mut f32);
    gr_get_lfo1amt()->f32; gr_get_lfo2amt()->f32;
    gr_get_cv1amt()->f32; gr_get_cv2amt()->f32;
    conv_lin_time_to_frac(f32)->f32; conv_exp_time_to_frac(f32)->f32;
    conv_frac_to_lin_time(f32)->f32; conv_frac_to_exp_time(f32)->f32;
    gr_get_vu()->f32; gr_get_vu_clipped()->i32; get_dsp_usage()->f32;
    gr_get_sample_pos()->f32; gr_get_center_pos()->f32;
    gr_get_shift_enabled()->i32; gr_get_shift_explicitly_pressed()->i32;
    set_screen(i32); phui_actuate_button(i32,i32);
    phui_set_setpoints(i32); set_led_brightness(i32); gr_set_adsr_slider_mode(i32);
    gr_set_cc2cv(i32); gr_set_ccvis(i32); gr_set_grainstop(i32);
    midi_set_mpe_enabled(i32); midi_set_channel(i32,i32); gr_set_pitchbend_range(f32);
    gr_set_monitor_level(f32); set_precision_cc_enabled(i32);
    phui_get_activity(*mut f32,*mut f32,*mut u8,*mut f32,*mut f32);
    // Additional exports inspected at 0x22cac, 0x18aac, 0x23778, 0x232e8.
    phui_set_playtogglemode(i32); synth_set_multi_preset(i32);
    set_voice_vol(i32,f32); handle_note_slider(i32,i32); recstop_lfo_wave();
    // Stock PatchConfigScreen setters for patch flags gr_ipc2patch never
    // applies (0x1ebe8, 0x1b558, 0x1f5bc); gr_patch2ipc copies them back.
    gr_set_freescale(i32); gr_set_mpe_pos_clip_enabled(i32); gr_set_lfo_delay_enabled(i32);
    synth_focus_part(i32);
    gr_focus_part(i32); synth_enable_part(i32)->i32; synth_disable_part(i32)->i32;
    alsamidi_restart(); arecord_connect_sampler();
}

pub fn preflight(path: &Path) -> Result<String> {
    if !cfg!(all(
        target_os = "linux",
        target_arch = "arm",
        target_pointer_width = "32",
        target_env = "gnu"
    )) {
        return Err(
            "Device mode requires 32-bit ARM Linux on the GR-1. Use desktop mode on this computer."
                .into(),
        );
    }
    let model = fs::read_to_string("/proc/device-tree/model").map_err(|e| e.to_string())?;
    if !model.contains("Raspberry Pi") {
        return Err("The target is not a Raspberry Pi".into());
    }
    let cards = fs::read_to_string("/proc/asound/cards").map_err(|e| e.to_string())?;
    if !cards.contains("sndrpihifiberry") {
        return Err(
            "GR-1 audio card is absent; native initialization can reboot without it".into(),
        );
    }
    if !Path::new("/dev/ttyAMA0").exists() {
        return Err("GR-1 panel UART is absent".into());
    }
    for entry in fs::read_dir("/proc").map_err(|e| e.to_string())?.flatten() {
        if entry.file_name().to_string_lossy().parse::<u32>().is_ok() {
            if let Ok(bytes) = fs::read(entry.path().join("cmdline")) {
                let command = String::from_utf8_lossy(&bytes);
                if command.contains("grmain_") || command.contains("grmain.exe") {
                    return Err("Stock GR-1 application is still running; stop it before launching this host".into());
                }
            }
        }
    }
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if format!("{:x}", Sha256::digest(&bytes)) != ENGINE_SHA {
        return Err("Engine is not the pinned original 3.4.4 payload".into());
    }
    Ok(format!(
        "{}; original 3.4.4 engine; GR-1 audio and UART present",
        model.trim_end_matches('\0')
    ))
}

pub struct Engine {
    pub api: Api,
    pub panel: &'static crate::panel::Input,
    pub midi: &'static crate::midi::Input,
    ipc: NonNull<Ipc>,
    _library: ManuallyDrop<Library>,
    playing: *const u8,
    /// One byte per Play voice; set_voice_vol acts only while it is set.
    playing_notes: *const u8,
    sliders: *const i32,
    voice_map: *const i32,
    /// Per-engine-voice level (velos): set at trigger and by set_voice_vol.
    voice_levels: *const f32,
    grain_reader: super::grains::Reader,
    one_to_one: *mut u8,
    aux_recording: *const u8,
    sampler_connected: *const u8,
    master_volume: *const f32,
    active_patch: *const *const u8,
    /// gr_backup_mt_preset's copy of a multi (0x18a04), which
    /// gr_multitimbral_ipc2engine takes before its walk.
    backup_multi: *const super::abi::Multi,
    macro_patches: *mut u8,
    macro_setters: [unsafe extern "C" fn(*mut u8, f32); 9],
    vu_clipped: *const i32,
    vu_soft_clipped: *const i32,
    mcu_uart: Option<*const i32>,
    mod_values: unsafe extern "C" fn(*const u8, *mut f32),
    _single_caller: PhantomData<Rc<()>>,
    events: File,
    gui_messages: super::gui_pipe::Consumer,
    blink: File,
    _panel: File,
    panel_stream: PanelStream,
    _host_lock: File,
}
#[derive(Debug, PartialEq)]
pub struct PanelEvent {
    pub action: u8,
    pub value: u8,
    pub text: Option<String>,
}
#[derive(Default)]
pub struct PanelStream {
    buffer: Vec<u8>,
    first_encoder: Option<u8>,
}
impl PanelStream {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }
    pub fn drain(&mut self) -> Vec<PanelEvent> {
        frames(&mut self.buffer)
            .into_iter()
            .filter(|event| {
                if event.action == 5 && self.first_encoder.is_none() {
                    // The MCU retains its absolute count across host restarts.
                    // The native handler's previous count starts at zero, so its
                    // first delta has no valid reference. By this report the
                    // engine has updated it; later reports are real movement. Sync once
                    // per connection, including reports on the main screen.
                    self.first_encoder = Some(event.value);
                    false
                } else {
                    true
                }
            })
            .collect()
    }
}
pub fn frames(buffer: &mut Vec<u8>) -> Vec<PanelEvent> {
    let mut out = vec![];
    let mut consumed = 0;
    while buffer.len() - consumed >= 2 {
        let action = buffer[consumed];
        let value = buffer[consumed + 1];
        let text_len = if action == 21 || action == 23 {
            value as usize
        } else {
            0
        };
        if buffer.len() - consumed < 2 + text_len {
            break;
        }
        out.push(PanelEvent {
            action,
            value,
            text: if text_len > 0 {
                Some(String::from_utf8_lossy(&buffer[consumed + 2..consumed + 2 + text_len]).into())
            } else {
                None
            },
        });
        consumed += 2 + text_len;
    }
    buffer.drain(..consumed);
    out
}
fn pipe(path: &str) -> Result<File> {
    if !fs::metadata(path)
        .map_err(|e| format!("{path}: {e}"))?
        .file_type()
        .is_fifo()
    {
        return Err(format!("{path} is not a named pipe"));
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| e.to_string())
}
impl Engine {
    pub fn master_volume(&self) -> f32 {
        unsafe { self.master_volume.read_volatile() }
    }
    pub fn select_lfo(&mut self, slot: usize, source: usize, shape: i32, dest: usize, amount: f32) {
        unsafe {
            (self.api.gr_set_lfo)(source as u32, shape as u32, dest as u32, -1., -1.);
            // Same source-amount metadata written by the physical Amount handler.
            // The public API reserves -1 as "unchanged", so it cannot write -100%.
            self.macro_patches
                .add(slot * 0x1838 + 0x3f8 + source * 0x48)
                .cast::<f32>()
                .write_volatile(amount);
        }
    }
    pub fn sampler_connected(&self) -> bool {
        unsafe { self.sampler_connected.read_volatile() != 0 }
    }
    pub fn input_clipped(&self) -> bool {
        // gr_get_vu_clipped reads these two flags, but also logs every call.
        unsafe { self.vu_clipped.read_volatile() != 0 || self.vu_soft_clipped.read_volatile() != 0 }
    }
    /// Pinned Matrix::get_mod_values @0x207a4 copies exactly nine floats:
    /// LFO1, LFO2, CV1, CV2, timbre, aftertouch, lift, velocity, pitch.
    /// Same active Patch +0x3dc as gr_get_lfo_speeds, read only on the UI caller.
    pub fn modulation_outputs(&self) -> Option<[Option<f32>; 9]> {
        let patch = unsafe { self.active_patch.read_volatile() };
        unsafe { Self::read_modulation(patch, self.mod_values) }
    }
    unsafe fn read_modulation(
        patch: *const u8,
        copy: unsafe extern "C" fn(*const u8, *mut f32),
    ) -> Option<[Option<f32>; 9]> {
        if patch.is_null() {
            return None;
        }
        let mut values = [0.; 9];
        unsafe {
            copy(patch.add(0x3dc), values.as_mut_ptr());
        }
        Some(values.map(|v| v.is_finite().then_some(v)))
    }
    pub fn open(path: &Path) -> Result<Self> {
        preflight(path)?;
        // Two replacement processes must not acquire the same panel/audio device.
        let host_lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open("/tmp/gr1-ui-host.lock")
            .map_err(|e| e.to_string())?;
        if unsafe { libc::flock(host_lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err("Another Rust GR-1 host is running".into());
        }
        // Resolve everything before native initialization changes device state.
        let lib: Library = unsafe {
            libloading::os::unix::Library::open(Some(path), libc::RTLD_NOW | libc::RTLD_LOCAL)
        }
        .map(Library::from)
        .map_err(|e| e.to_string())?;
        let midi_bridge = unsafe { super::midi::prepare(&lib) }?;
        let uart_ready = unsafe { super::uart::prepare(&lib) }
            .map_err(|error| {
                eprintln!("[gr1-uart-ready] UART ready-byte gate unavailable: {error}")
            })
            .ok();
        let mcu_uart = unsafe { lib.get::<*const i32>(b"mcu_uart\0") }
            .ok()
            .map(|symbol| *symbol);
        let panel_bridge = unsafe { super::panel::prepare(&lib) }?;
        let gui_writer = unsafe { super::gui_pipe::prepare(&lib) }?;
        let grain_reader = unsafe { super::grains::Reader::bind(&lib) }?;
        let nes_audio_bridge = unsafe { super::nes_audio::prepare(&lib) }?;
        let resonator = crate::resonator::Processor::load(
            &path
                .parent()
                .unwrap_or(Path::new("."))
                .join("libgr1-resonator.so"),
        )
        .map_err(|error| eprintln!("Resonator unavailable: {error}"))
        .ok();
        let api = unsafe { Api::load(&lib) }?;
        // Pinned Patch array stride, base fields and narrow setter call shapes:
        // docs/performance-macros.md. Resolve before initialization.
        let macro_patches = unsafe {
            *lib.get::<*mut u8>(b"patches\0")
                .map_err(|e| e.to_string())?
        };
        let mut macro_setters = Vec::new();
        for name in [
            b"_ZN5Patch14set_center_posEf\0".as_slice(),
            b"_ZN5Patch19set_grain_size_baseEf\0",
            b"_ZN5Patch14set_spray_baseEf\0",
            b"_ZN5Patch16set_density_baseEf\0",
            b"_ZN5Patch8set_scanEf\0",
            b"_ZN5Patch17set_panspray_baseEf\0",
            b"_ZN5Patch13set_cutoff_hzEf\0",
            b"_ZN5Patch13set_resonanceEf\0",
            b"_ZN5Patch15set_tuning_baseEf\0",
        ] {
            macro_setters.push(unsafe {
                *lib.get::<unsafe extern "C" fn(*mut u8, f32)>(name)
                    .map_err(|e| e.to_string())?
            });
        }
        let macro_setters = macro_setters
            .try_into()
            .map_err(|_| "Expected nine macro setters")?;
        let playing = unsafe {
            *lib.get::<*const u8>(b"playing\0")
                .map_err(|e| e.to_string())?
        };
        let playing_notes = unsafe {
            *lib.get::<*const u8>(b"playing_notes\0")
                .map_err(|e| e.to_string())?
        };
        let one_to_one = unsafe {
            *lib.get::<*mut u8>(b"one2one_flag\0")
                .map_err(|e| e.to_string())?
        };
        let aux_recording = unsafe {
            *lib.get::<*const u8>(b"lfo_record_active\0")
                .map_err(|e| e.to_string())?
        };
        let sampler_connected = unsafe {
            *lib.get::<*const u8>(b"sampler_connected\0")
                .map_err(|e| e.to_string())?
        };
        let master_volume = unsafe {
            *lib.get::<*const f32>(b"master_volume\0")
                .map_err(|e| e.to_string())?
        };
        let sliders = unsafe {
            *lib.get::<*const i32>(b"slider_values\0")
                .map_err(|e| e.to_string())?
        };
        let voice_map = unsafe {
            *lib.get::<*const i32>(b"playmode2engine_voicemap\0")
                .map_err(|e| e.to_string())?
        };
        // A Play voice's level is velos: synth_set_voice_vol @0x1e7b4 and
        // synth_trigger_key_voice write it. voice_amps is Patch::set_amp's
        // modulated amplitude (render/housekeeping), not the level.
        let voice_levels = unsafe {
            *lib.get::<*const f32>(b"velos\0")
                .map_err(|e| e.to_string())?
        };
        // Pinned 3.4.4 readback contract: oscillator readback as f32 values.
        let vu_clipped = unsafe {
            *lib.get::<*const i32>(b"vu_clipped\0")
                .map_err(|e| e.to_string())?
        };
        let vu_soft_clipped = unsafe {
            *lib.get::<*const i32>(b"vu_soft_clipped\0")
                .map_err(|e| e.to_string())?
        };
        let active_patch = unsafe {
            *lib.get::<*const *const u8>(b"active_patch\0")
                .map_err(|e| e.to_string())?
        };
        let backup_multi = unsafe {
            *lib.get::<*const super::abi::Multi>(b"backup_multi_preset\0")
                .map_err(|e| e.to_string())?
        };
        let mod_values = unsafe {
            *lib.get::<unsafe extern "C" fn(*const u8, *mut f32)>(
                b"_ZN6Matrix14get_mod_valuesEPf\0",
            )
            .map_err(|e| e.to_string())?
        };
        let ipc = NonNull::new(unsafe { libc::calloc(1, std::mem::size_of::<Ipc>()) } as *mut Ipc)
            .ok_or("Cannot allocate native state")?;
        // Once initialized, neither this memory nor the library may be released.
        let library = ManuallyDrop::new(lib);
        unsafe {
            nes_audio_bridge.install_with_processor(resonator)?;
        }
        let midi = unsafe { midi_bridge.install() }?;
        let panel = unsafe { panel_bridge.install() }?;
        unsafe {
            (api.libgr_create)();
            if let Some(uart) = mcu_uart {
                let flushed = super::uart::flush_startup_input(uart.read_volatile(), true);
                if flushed > 0 {
                    eprintln!(
                        "[gr1-uart-ready] flushed {flushed} stale UART RX bytes after init_mcu_proto"
                    );
                }
            }
            (api.ipc_init)(ipc.as_ptr());
            (api.phui_init)();
        }
        let events = pipe("/tmp/grui_pipe")?;
        let blink = pipe("/tmp/blinkpipe")?;
        let panel_pipe = pipe("/tmp/phui_pipe")?;
        let gui_messages = unsafe { gui_writer.install(&events) }?;
        if let Some(uart_ready) = uart_ready {
            if let Err(error) = unsafe { uart_ready.install() } {
                eprintln!(
                    "[gr1-uart-ready] UART ready-byte gate not installed ({error}); using native read"
                );
            }
        }
        unsafe {
            (api.gr_init_synthesis)();
        }
        Ok(Self {
            api,
            panel,
            midi,
            ipc,
            _library: library,
            playing,
            playing_notes,
            sliders,
            voice_map,
            voice_levels,
            grain_reader,
            one_to_one,
            aux_recording,
            sampler_connected,
            master_volume,
            active_patch,
            backup_multi,
            macro_patches,
            macro_setters,
            vu_clipped,
            vu_soft_clipped,
            mcu_uart,
            mod_values,
            _single_caller: PhantomData,
            events,
            gui_messages,
            blink,
            _panel: panel_pipe,
            panel_stream: PanelStream::default(),
            _host_lock: host_lock,
        })
    }
    pub fn start(&mut self) -> Result<()> {
        trace_threads("before-native-start");
        unsafe {
            if let Some(uart) = self.mcu_uart {
                let flushed = super::uart::flush_startup_input(uart.read_volatile(), false);
                if flushed > 0 {
                    eprintln!("[gr1-uart-ready] flushed {flushed} pre-synthesis UART RX bytes");
                }
            }
            (self.api.libgr_start_synthesis)();
            (self.api.start_audio)();
            (self.api.gr_disable_preview)();
            (self.api.set_screen)(0);
        }
        #[cfg(target_os = "linux")]
        {
            // The vendor start call promotes its caller to FIFO priority 1.
            // CPU rasterization at that priority caused audio underruns on the
            // GR-1; changing only this thread to SCHED_OTHER removed them in
            // the same-process comparison. Keep CPU 0 affinity and leave the
            // native audio/grain workers' real-time policies untouched.
            let param = libc::sched_param { sched_priority: 0 };
            if unsafe { libc::sched_setscheduler(0, libc::SCHED_OTHER, &param) } != 0 {
                return Err(format!(
                    "Cannot return UI thread to normal scheduling: {}",
                    std::io::Error::last_os_error()
                ));
            }
        }
        trace_threads("after-native-start");
        Ok(())
    }
    /// Read parameter bases, not per-voice native modulation outputs.
    pub fn macro_raw(&self, slot: usize) -> [f32; 9] {
        assert!(slot < 32);
        const OFFSETS: [usize; 9] = [
            0x2f0, 0x220, 0x234, 0x218, 0x2e4, 0x238, 0x24c, 0x260, 0x264,
        ];
        std::array::from_fn(|i| unsafe {
            self.macro_patches
                .add(slot * 0x1838 + OFFSETS[i])
                .cast::<f32>()
                .read_volatile()
        })
    }
    pub fn macro_write(&mut self, slot: usize, target: usize, value: f32) -> f32 {
        assert!(slot < 32 && target < 9 && value.is_finite());
        unsafe {
            let patch = self.macro_patches.add(slot * 0x1838);
            if target == 0 {
                // Housekeeping adds scan travel to this base at 0x13278.
                // set_center_pos would clear the independent scan accumulator.
                patch.add(0x2f0).cast::<f32>().write_volatile(value);
            } else {
                (self.macro_setters[target])(patch, value);
            }
        }
        self.macro_raw(slot)[target]
    }
    pub fn snapshot(&mut self) -> Ipc {
        unsafe {
            (self.api.gr_patch2ipc)();
            std::ptr::read_volatile(self.ipc.as_ptr())
        }
    }
    pub fn raw_snapshot(&self) -> Ipc {
        unsafe { std::ptr::read_volatile(self.ipc.as_ptr()) }
    }
    pub fn apply_patch(&mut self, value: &Ipc) {
        // Preserve global settings and multi configuration; this copies patch fields only.
        // Like the stock host, copies are not atomic with respect to native workers.
        let before = self.raw_snapshot();
        let mut state = before;
        for key in super::abi::PATCH_FIELDS {
            state.set_number(key, value.number(key).unwrap());
        }
        state.name = value.name;
        state.sample = value.sample;
        state.version = value.version;
        state.aux_buf = value.aux_buf;
        state.mod_matrix = value.mod_matrix;
        state.western_scale = value.western_scale;
        unsafe {
            self.write_changes(&before, &state);
            (self.api.gr_ipc2patch)();
        }
    }
    pub fn edit_global(&mut self, f: impl FnOnce(&mut Ipc)) {
        let before = self.raw_snapshot();
        let mut state = before;
        f(&mut state);
        unsafe {
            self.write_changes(&before, &state);
        }
    }
    unsafe fn write_changes(&mut self, before: &Ipc, after: &Ipc) {
        let a = before as *const Ipc as *const u32;
        let b = after as *const Ipc as *const u32;
        for i in 0..std::mem::size_of::<Ipc>() / 4 {
            if *a.add(i) != *b.add(i) {
                std::ptr::write_volatile((self.ipc.as_ptr() as *mut u32).add(i), *b.add(i));
            }
        }
    }
    pub fn set_panel_mode(&mut self, matrix: bool) {
        unsafe {
            std::ptr::write_volatile(self.one_to_one, u8::from(!matrix));
        }
    }
    pub fn panel_mode(&self) -> bool {
        unsafe { std::ptr::read_volatile(self.one_to_one) == 0 }
    }
    pub fn aux_active(&self) -> bool {
        unsafe { std::ptr::read_volatile(self.aux_recording) != 0 }
    }
    pub fn aux_record(&mut self, on: bool) {
        if self.aux_active() != on {
            unsafe {
                (self.api.recstop_lfo_wave)();
            }
        }
    }
    pub fn voice_controls(&self, part: usize) -> ([Option<i32>; 4], [Option<f32>; 4]) {
        let sliders = std::array::from_fn(|i| {
            let v = unsafe { std::ptr::read_volatile(self.sliders.add(i)) };
            (0..=1023).contains(&v).then_some(v)
        });
        let levels = std::array::from_fn(|i| {
            let voice = unsafe { std::ptr::read_volatile(self.voice_map.add(i * 4 + part)) };
            if (0..88).contains(&voice) {
                Some(unsafe { std::ptr::read_volatile(self.voice_levels.add(voice as usize)) })
            } else {
                None
            }
        });
        (sliders, levels)
    }
    pub fn read_grains(&self, part: usize, slot: usize, output: &mut Vec<super::grains::Grain>) {
        self.grain_reader.read(part, slot, output);
    }
    /// Whether Play voice `voice` (0..4) is sounding: set_voice_vol @0x23778
    /// reaches the engine only while playing_notes[voice] is set.
    /// The multi the last gr_multitimbral_ipc2engine walk started from, as it
    /// backed it up first: its stored focus, before each enable rewrote it.
    pub fn walked_multi(&self) -> super::abi::Multi {
        unsafe { self.backup_multi.read_unaligned() }
    }
    pub fn voice_playing(&self, voice: usize) -> bool {
        voice < 4 && unsafe { std::ptr::read_volatile(self.playing_notes.add(voice)) != 0 }
    }
    pub fn playing(&self) -> bool {
        unsafe { std::ptr::read_volatile(self.playing) != 0 }
    }
    pub fn events(&mut self) -> Result<Vec<PanelEvent>> {
        super::gui_pipe::trace();
        let mut bytes = [0; 4096];
        // Bounded work per frame so a busy MIDI/panel stream cannot starve rendering.
        for _ in 0..8 {
            self.gui_messages.flush()?;
            match self.events.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => self.panel_stream.push(&bytes[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.to_string()),
            }
        }
        for _ in 0..8 {
            match self.blink.read(&mut bytes) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(self.panel_stream.drain())
    }
    /// The first encoder report, which set the reference and was not delivered.
    pub fn encoder_reference(&self) -> Option<u8> {
        self.panel_stream.first_encoder
    }
    pub fn string(path: &Path) -> Result<CString> {
        CString::new(path.to_str().ok_or("Path is not UTF-8")?).map_err(|e| e.to_string())
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        // Process exit reclaims native workers. Its stop_all_threads can hang and
        // does not join the fan, so unloading or freeing IPC would be unsafe.
        unsafe {
            (self.api.gr_mute_sound)();
            (self.api.gr_all_notes_off)();
        }
    }
}

#[cfg(target_os = "linux")]
fn trace_threads(phase: &str) {
    if std::env::var_os("GR1_UI_TRACE").is_none() {
        return;
    }
    let Ok(entries) = fs::read_dir("/proc/self/task") else {
        return;
    };
    let mut tasks = entries.flatten().map(|e| e.path()).collect::<Vec<_>>();
    tasks.sort();
    for task in tasks {
        let Some(tid) = task
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.parse::<i32>().ok())
        else {
            continue;
        };
        let status = fs::read_to_string(task.join("status")).unwrap_or_default();
        let name = fs::read_to_string(task.join("comm")).unwrap_or_default();
        let cpus = status
            .lines()
            .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))
            .unwrap_or("unknown")
            .trim();
        let mut param = libc::sched_param { sched_priority: 0 };
        let policy = unsafe { libc::sched_getscheduler(tid) };
        if unsafe { libc::sched_getparam(tid, &mut param) } == 0 {
            eprintln!("[gr1-thread] phase={phase} tid={tid} name={} policy={policy} priority={} cpus={cpus}", name.trim(), param.sched_priority);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn trace_threads(_phase: &str) {}

#[cfg(test)]
mod modulation_readback_tests {
    use super::*;
    // Native-format memory fixture for the statically inspected nine-word
    // copy at 0x207a4; the proprietary engine is never loaded by this test.
    unsafe extern "C" fn copy_fixture(matrix: *const u8, output: *mut f32) {
        for n in 0..9 {
            output
                .add(n)
                .write_unaligned(matrix.add(0x18 + n * 0x48).cast::<f32>().read_unaligned());
        }
    }
    #[test]
    fn nine_matrix_sources_keep_cv_rows_and_reject_absent_or_nonfinite_readback() {
        let mut patch = vec![0u8; 0x3dc + 0x260];
        let values = [-1., 0.25, -0.75, 0.875, 0.1, 0.2, 0.3, 0.4, 0.5];
        for (n, v) in values.into_iter().enumerate() {
            unsafe {
                patch
                    .as_mut_ptr()
                    .add(0x3dc + 0x18 + n * 0x48)
                    .cast::<f32>()
                    .write_unaligned(v);
            }
        }
        let result = unsafe { Engine::read_modulation(patch.as_ptr(), copy_fixture) }.unwrap();
        assert_eq!(result, values.map(Some));
        assert_eq!(result[super::super::abi::CV1_MOD_IDX as usize], Some(-0.75));
        assert_eq!(result[super::super::abi::CV2_MOD_IDX as usize], Some(0.875));
        assert_eq!(
            unsafe { Engine::read_modulation(std::ptr::null(), copy_fixture) },
            None
        );
        unsafe {
            patch
                .as_mut_ptr()
                .add(0x3dc + 0xa8)
                .cast::<f32>()
                .write_unaligned(f32::NAN);
        }
        let invalid_cv = unsafe { Engine::read_modulation(patch.as_ptr(), copy_fixture) }.unwrap();
        assert_eq!(invalid_cv[2], None);
        assert_eq!(invalid_cv[0], Some(-1.));
        assert_eq!(invalid_cv[1], Some(0.25));
        assert_eq!(invalid_cv[3], Some(0.875));
    }
}
