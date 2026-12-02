//! Explicit diagnostic only. One audio writer; UI reads infrequently published
//! counters. The audio caller allocates nothing, logs nothing and takes no lock.
use std::{
    cell::UnsafeCell,
    sync::atomic::{AtomicU32, Ordering::SeqCst},
};

#[derive(Clone, Copy)]
pub(super) struct Mark {
    wall: u64,
    cpu: u64,
}
impl Mark {
    pub(super) fn now() -> Option<Self> {
        fn clock(id: libc::clockid_t) -> Option<u64> {
            let mut t = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            (unsafe { libc::clock_gettime(id, &mut t) } == 0)
                .then_some(t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000)
        }
        Some(Self {
            wall: clock(libc::CLOCK_MONOTONIC)?,
            cpu: clock(libc::CLOCK_THREAD_CPUTIME_ID)?,
        })
    }
}
#[derive(Default)]
struct Writer {
    last: Option<(Mark, Mark)>,
    values: [u32; 21],
}
impl Writer {
    fn observe(&mut self, start: Mark, end: Mark, frames: u32) {
        let cpu = end.cpu.saturating_sub(start.cpu) as u32;
        let wall = end.wall.saturating_sub(start.wall) as u32;
        let outside = self
            .last
            .map_or(0, |(_, last)| start.cpu.saturating_sub(last.cpu) as u32);
        let entry_gap = self
            .last
            .map_or(0, |(last, _)| start.wall.saturating_sub(last.wall) as u32);
        let cycle = cpu.saturating_add(outside);
        let v = &mut self.values;
        v[0] = v[0].wrapping_add(1);
        v[1] = v[1].wrapping_add(frames);
        v[2] = v[2].wrapping_add(cpu);
        v[3] = v[3].wrapping_add(cycle);
        if cpu > v[4] {
            v[4] = cpu;
            v[11] = frames;
        }
        v[5] = v[5].max(wall);
        v[6] = v[6].max(outside);
        if cycle > v[7] {
            v[7] = cycle;
            v[9] = (start.wall / 1_000_000) as u32;
            v[10] = frames;
        }
        v[8] = v[8].max(entry_gap);
        if frames != 0 {
            // Compare variable-size callbacks using their own audio duration.
            let load = (cycle as u64 * 44_100 / frames as u64) as u32;
            if load > v[12] {
                v[12] = load;
                v[13] = (start.wall / 1_000_000) as u32;
                v[14..21].copy_from_slice(&[
                    frames,
                    cpu,
                    wall,
                    outside,
                    entry_gap,
                    start.wall as u32,
                    (start.wall >> 32) as u32,
                ]);
            }
        }
        self.last = Some((start, end));
    }
}
pub(super) struct Timing {
    writer: UnsafeCell<Writer>,
    revision: AtomicU32,
    published: [AtomicU32; 21],
}
// Only the sole pinned converter callback may call finish. UI only calls trace.
unsafe impl Sync for Timing {}
impl Default for Timing {
    fn default() -> Self {
        Self {
            writer: UnsafeCell::new(Writer::default()),
            revision: AtomicU32::new(0),
            published: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}
impl Timing {
    pub(super) unsafe fn finish(&self, start: Mark, frames: u32) {
        let Some(end) = Mark::now() else { return };
        let writer = &mut *self.writer.get();
        writer.observe(start, end, frames);
        // About three publications per second; no shared counter writes on
        // the other callbacks. All time accounting is on the audio thread.
        if writer.values[0] % 64 == 0 {
            self.revision.fetch_add(1, SeqCst);
            for (dst, value) in self.published.iter().zip(writer.values) {
                dst.store(value, SeqCst);
            }
            self.revision.fetch_add(1, SeqCst);
        }
    }
    pub(super) fn trace(&self) -> String {
        let mut v = [0; 21];
        for _ in 0..3 {
            let before = self.revision.load(SeqCst);
            if before % 2 != 0 {
                continue;
            }
            v = self.published.each_ref().map(|a| a.load(SeqCst));
            if self.revision.load(SeqCst) == before {
                break;
            }
        }
        format!("[gr1-audio] calls={} frames={} hook_cpu_us_total={} cycle_cpu_us_total={} hook_cpu_us_max={} hook_wall_us_max={} outside_cpu_us_max={} cycle_cpu_us_max={} entry_gap_wall_us_max={} cycle_peak_monotonic_s={} cycle_peak_frames={} hook_peak_frames={} cycle_load_ppm_max={} cycle_load_peak_monotonic_s={} load_peak_frames={} load_peak_hook_cpu_us={} load_peak_hook_wall_us={} load_peak_outside_cpu_us={} load_peak_entry_gap_wall_us={} load_peak_monotonic_us_low={} load_peak_monotonic_us_high={}",v[0],v[1],v[2],v[3],v[4],v[5],v[6],v[7],v[8],v[9],v[10],v[11],v[12],v[13],v[14],v[15],v[16],v[17],v[18],v[19],v[20])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_callback_cpu_from_native_work_and_off_cpu_delay() {
        let mut writer = Writer::default();
        writer.observe(
            Mark {
                wall: 1_000_000,
                cpu: 100,
            },
            Mark {
                wall: 1_001_000,
                cpu: 600,
            },
            256,
        );
        writer.observe(
            Mark {
                wall: 1_020_000,
                cpu: 1600,
            },
            Mark {
                wall: 1_023_000,
                cpu: 2100,
            },
            256,
        );
        assert_eq!(
            writer.values,
            [
                2, 512, 1000, 2000, 500, 3000, 1000, 1500, 20000, 1, 256, 256, 258398, 1, 256, 500,
                3000, 1000, 20000, 1_020_000, 0
            ]
        );
        // A larger callback can take more CPU while leaving more headroom.
        let mut writer = Writer::default();
        writer.observe(
            Mark {
                wall: 1_000_000,
                cpu: 100,
            },
            Mark {
                wall: 1_002_000,
                cpu: 2100,
            },
            1024,
        );
        writer.observe(
            Mark {
                wall: 2_000_000,
                cpu: 2300,
            },
            Mark {
                wall: 2_000_800,
                cpu: 3100,
            },
            64,
        );
        assert_eq!(writer.values[7], 2000);
        assert_eq!(writer.values[10], 1024);
        assert_eq!(writer.values[11], 1024);
        assert_eq!(writer.values[12], 689062);
        assert_eq!(writer.values[13], 2);
    }
}
