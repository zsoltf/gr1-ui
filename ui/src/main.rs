mod app;
mod appearance;
mod audio_graph;
mod capture;
mod catalog;
mod compare;
mod device;
mod draw;
mod effect_chain;
mod follower;
mod macros;
mod midi;
mod motion;
mod nes;
mod nes_audio;
mod numberz;
mod panel;
mod post_fx;
mod resonator;
fn record_fatal(message: &str) {
    if let Some(path) = std::env::var_os("GR1_PHOENIX_ERROR_FILE") {
        let _ = std::fs::write(path, format!("{message}\n"));
    }
}

fn main() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        record_fatal(&format!("GR-1 Phoenix panic: {info}"));
        default_hook(info);
    }));
    if let Err(error) = app::run() {
        let message = format!("GR-1 Phoenix: {error}");
        record_fatal(&message);
        eprintln!("{message}");
        std::process::exit(1);
    }
}
