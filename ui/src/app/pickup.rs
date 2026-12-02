//! Physical return guidance, shared by faders, macro mapping and knob readouts.
use super::*;
use crate::panel::{Pickup, MACRO_FADERS};

#[derive(Debug, PartialEq)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
    Clockwise,
    Counterclockwise,
    Match,
}

fn direction(pickup: Pickup) -> Direction {
    if (pickup.raw - pickup.goal).abs() <= 2 {
        Direction::Match
    } else if pickup.pot < 7 {
        if pickup.raw > pickup.goal {
            Direction::Up
        } else {
            Direction::Down
        }
    } else if pickup.pot == 21 {
        if pickup.raw > pickup.goal {
            Direction::Left
        } else {
            Direction::Right
        }
    } else if pickup.raw > pickup.goal {
        Direction::Counterclockwise
    } else {
        Direction::Clockwise
    }
}

pub(super) fn draw_direction(p: &mut Painter, pickup: Pickup, r: Rect) {
    let motion = direction(pickup);
    let (cx, cy) = ((r.0 + r.2 / 2) as f32, (r.1 + r.3 / 2) as f32);
    let mut points = Vec::new();
    match motion {
        Direction::Clockwise | Direction::Counterclockwise => {
            let sign = if motion == Direction::Clockwise {
                1.
            } else {
                -1.
            };
            let radius = r.2.min(r.3) as f32 * 0.34;
            for step in 0..=20 {
                let angle = sign * (-2.3 + step as f32 / 20. * 4.6);
                points.push((cx + radius * angle.cos(), cy + radius * angle.sin()));
            }
        }
        Direction::Up => points.extend([(cx, (r.1 + r.3 - 3) as f32), (cx, (r.1 + 3) as f32)]),
        Direction::Down => points.extend([(cx, (r.1 + 3) as f32), (cx, (r.1 + r.3 - 3) as f32)]),
        Direction::Left => points.extend([((r.0 + r.2 - 3) as f32, cy), ((r.0 + 3) as f32, cy)]),
        Direction::Right => points.extend([((r.0 + 3) as f32, cy), ((r.0 + r.2 - 3) as f32, cy)]),
        Direction::Match => return,
    }
    let width = if r.2.min(r.3) >= 24 { 3 } else { 2 };
    p.stroke(&points, width, AMBER);
    let tip = points[points.len() - 1];
    let previous = points[points.len() - 2];
    let (dx, dy) = (tip.0 - previous.0, tip.1 - previous.1);
    let length = dx.hypot(dy);
    let (tx, ty) = (dx / length, dy / length);
    let head = r.2.min(r.3) as f32 * 0.25;
    let base = (tip.0 - tx * head, tip.1 - ty * head);
    p.stroke(
        &[
            (base.0 - ty * head * 0.65, base.1 + tx * head * 0.65),
            tip,
            (base.0 + ty * head * 0.65, base.1 - tx * head * 0.65),
        ],
        width,
        AMBER,
    );
}

impl App {
    pub(super) fn fader_pickups(&self) -> Option<[Option<Pickup>; 4]> {
        if self
            .touch
            .fader_at
            .is_none_or(|at| at.elapsed() >= super::status::TOUCH_HOLD)
            || self.assignment_input().held()
            || (self.tab != 0 && self.rack_ui.input.bindings[..4].iter().any(Option::is_some))
        {
            return None;
        }
        let pickups = MACRO_FADERS.map(|id| self.assignment_input().pickup_for(id as usize));
        pickups.iter().any(Option::is_some).then_some(pickups)
    }
    pub(super) fn draw_fader_pickup(&self, p: &mut Painter) -> bool {
        let Some(pickups) = self.fader_pickups() else {
            return false;
        };
        p.rect(Rect(0, 424, 800, 56), WELL);
        p.rect(Rect(0, 424, 800, 1), AMBER);
        for (m, pickup) in pickups.into_iter().enumerate() {
            let x = 12 + m as i32 * 200;
            let name = ["A", "D", "S", "R"][m];
            let Some(pickup) = pickup else {
                p.text_in(Face::Bold, x, 434, 24, name, INK2);
                p.stroke(
                    &[
                        ((x + 65) as f32, 448.),
                        ((x + 70) as f32, 453.),
                        ((x + 81) as f32, 439.),
                    ],
                    3,
                    INK2,
                );
                continue;
            };
            p.text_in(Face::Bold, x, 434, 24, name, INK);
            draw_direction(p, pickup, Rect(x + 62, 430, 24, 30));

            // Low ADC means the physical fader is at the top.
            let y =
                |raw: i32| 432 + (((raw - 6) as f32 / 1000.).clamp(0., 1.) * 40.).round() as i32;
            let rail = x + 142;
            p.rect(Rect(rail - 2, 432, 4, 40), OUTLINE);
            p.border(Rect(rail - 12, y(pickup.goal) - 4, 24, 9), INK);
            p.rect(Rect(rail - 9, y(pickup.raw) - 2, 18, 5), AMBER);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::panel_tests::Panel;
    use super::*;
    #[test]
    fn direction_follows_physical_sliders_and_rotary_knobs() {
        for (pot, raw, expected) in [
            (2, 806, Direction::Up),
            (2, 206, Direction::Down),
            (6, 806, Direction::Up),
            (6, 206, Direction::Down),
            (21, 806, Direction::Left),
            (21, 206, Direction::Right),
            (9, 806, Direction::Counterclockwise),
            (9, 206, Direction::Clockwise),
            (9, 507, Direction::Match),
        ] {
            assert_eq!(
                direction(Pickup {
                    pot,
                    virtual_pot: 9,
                    raw,
                    goal: 506
                }),
                expected
            );
        }
    }
    #[test]
    fn return_guidance_tracks_both_directions_and_clears_on_crossing() {
        let mut p = Panel::new();
        p.app.demo_clock = Some(100.);
        p.app.assignment_context();
        for id in [2, 1, 0, 3] {
            p.app.assignment_input().pot(id, id, 506);
        }
        p.app
            .assignment_input()
            .button(crate::panel::PERF, true, false);
        for (id, raw) in [(2, 806), (1, 206), (0, 706), (3, 306)] {
            p.app.assignment_input().pot(id, id, raw);
        }
        p.app.poll_assignment();
        assert!(
            p.app.fader_pickups().is_none(),
            "hidden during macro performance"
        );
        p.app
            .assignment_input()
            .button(crate::panel::PERF, true, false);
        p.app.poll_assignment();
        assert!(
            p.app.fader_pickups().is_none(),
            "return alone never displays pickup graphics"
        );
        p.app.assignment_input().pot(2, 2, 807); // actual fader movement, still displaced
        p.app.poll_assignment();
        let pickups = p.app.fader_pickups().unwrap();
        for (m, expected) in [
            Direction::Down,
            Direction::Down,
            Direction::Up,
            Direction::Down,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(direction(pickups[m].unwrap()), expected);
        }
        let moved = p.app.touch.fader_at.unwrap();
        p.app.touch.fader_at = Some(moved - super::super::status::TOUCH_HOLD);
        assert!(
            p.app.fader_pickups().is_none(),
            "graphics expire although native pickup remains pending"
        );
        assert!(p.app.assignment_input().pickup_for(2).is_some());
        p.app.assignment_input().pot(2, 2, 808);
        p.app.poll_assignment();
        assert!(
            p.app.fader_pickups().is_some(),
            "fresh movement shows guidance again"
        );
        p.app.render(&mut p.painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            p.painter
                .png(&std::path::PathBuf::from(dir).join("fader-return-guidance.png"))
                .unwrap();
        }
        for id in [2, 1, 0, 3] {
            let goal = p
                .app
                .assignment_input()
                .pickup_for(id as usize)
                .unwrap()
                .goal;
            assert_eq!(
                p.app.assignment_input().pot(id, id, goal),
                None,
                "matching never writes a native value"
            );
            assert!(p.app.assignment_input().pickup_for(id as usize).is_none());
            assert_eq!(
                p.app.assignment_input().pot(id, id, goal - 1),
                Some(goal - 1)
            );
        }
        assert!(p.app.fader_pickups().is_none());
    }
}
