mod app;
mod appearance;
mod catalog;
mod compare;
mod device;
mod draw;
mod macros;
mod nes;
mod nes_audio;
mod panel;
fn main() {
    if let Err(error) = app::run() {
        eprintln!("GR-1 UI: {error}");
        std::process::exit(1);
    }
}
