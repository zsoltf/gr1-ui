//! Reviewed NumberZ program identities and original control/gesture metadata.
use serde::Deserialize;
use std::sync::OnceLock;

pub const PROGRAM: &str = "post_numberz_program";
pub const PROGRAM_COUNT: usize = 53;
pub const CONTROLS: [&str; 4] = [
    "post_numberz_pot0",
    "post_numberz_pot1",
    "post_numberz_pot2",
    "post_numberz_mix",
];
#[derive(Deserialize)]
pub struct Choice {
    pub label: String,
    pub value: f32,
}
#[derive(Deserialize)]
pub struct Gesture {
    pub pot: usize,
    pub choices: Vec<Choice>,
}
#[derive(Deserialize)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub bank: String,
    pub description: String,
    pub labels: [String; 3],
    pub defaults: [f32; 3],
    pub gesture: Option<Gesture>,
}
#[derive(Deserialize)]
struct Catalog {
    programs: Vec<Program>,
}
pub fn programs() -> &'static [Program] {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    &CATALOG
        .get_or_init(|| {
            let catalog: Catalog =
                serde_json::from_str(include_str!("../assets/numberz/catalog.json"))
                    .expect("verified NumberZ catalog");
            assert_eq!(catalog.programs.len(), PROGRAM_COUNT);
            catalog
        })
        .programs
}
pub fn program(index: usize) -> &'static Program {
    &programs()[index.min(PROGRAM_COUNT - 1)]
}
/// The catalog's banks in order, each with its display name and the
/// contiguous program indices it holds.
pub fn banks() -> &'static [(String, std::ops::Range<usize>)] {
    static BANKS: OnceLock<Vec<(String, std::ops::Range<usize>)>> = OnceLock::new();
    BANKS.get_or_init(|| {
        let mut banks: Vec<(String, std::ops::Range<usize>)> = Vec::new();
        for (n, program) in programs().iter().enumerate() {
            match banks.last_mut() {
                Some((_, range)) if programs()[range.start].bank == program.bank => {
                    range.end = n + 1
                }
                _ => banks.push((bank_name(&program.bank), n..n + 1)),
            }
        }
        assert_eq!(
            banks.iter().map(|(_, r)| r.len()).sum::<usize>(),
            PROGRAM_COUNT,
            "banks are contiguous"
        );
        banks
    })
}
/// The bank holding a program.
pub fn bank_of(index: usize) -> usize {
    banks()
        .iter()
        .position(|(_, range)| range.contains(&index.min(PROGRAM_COUNT - 1)))
        .unwrap_or(0)
}
fn bank_name(bank: &str) -> String {
    match bank {
        "delay-glitch" => "Delay and glitch".into(),
        other => {
            let mut name = other.replace('-', " ");
            if let Some(first) = name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            name
        }
    }
}
