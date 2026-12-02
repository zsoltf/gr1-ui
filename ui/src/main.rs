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
fn main() {
    if let Err(error) = app::run() {
        eprintln!("GR-1 Phoenix: {error}");
        std::process::exit(1);
    }
}
