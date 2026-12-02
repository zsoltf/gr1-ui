//! Native GUI bytes pass through a preallocated inbox; only the UI writes FIFO.
use super::storage::Result;
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    fs::File,
    io::Write,
    os::{fd::AsRawFd, unix::fs::FileTypeExt},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*},
        Arc, OnceLock,
    },
};

type Send = unsafe extern "C" fn(*const c_void, usize) -> i32;
static WRITER: OnceLock<Arc<Writer>> = OnceLock::new();
// Save Performance can emit about400 messages before the UI polls again.
const CAPACITY: u32 = 1024;
// At least the Linux FIFO's atomic-message size; native GUI text is byte-sized.
const MESSAGE: usize = 4096;
#[derive(Clone, Copy)]
struct Message {
    len: usize,
    bytes: [u8; MESSAGE],
}
struct Slot {
    ready: AtomicBool,
    message: UnsafeCell<Message>,
}
// A producer exclusively reserves its slot through the atomic head/tail pair. It publishes ready
// only after writing; the sole consumer copies after Acquire. Head does not
// advance until that copy finishes, so a producer cannot reuse a live slot.
unsafe impl Sync for Slot {}
fn positions(head: u32, tail: u32) -> u64 {
    u64::from(head) | (u64::from(tail) << 32)
}
#[derive(Debug, PartialEq)]
enum ClaimError {
    Full,
    Changed,
}
struct Writer {
    slots: Box<[Slot]>,
    positions: AtomicU64,
    calls: AtomicU32,
    dropped: AtomicU32,
    contended: AtomicU32,
    oversized: AtomicU32,
    max_message: AtomicU32,
    reported: AtomicU32,
    reported_drops: AtomicU32,
}
impl Writer {
    fn new() -> Self {
        Self {
            slots: (0..CAPACITY)
                .map(|_| Slot {
                    ready: AtomicBool::new(false),
                    message: UnsafeCell::new(Message {
                        len: 0,
                        bytes: [0; MESSAGE],
                    }),
                })
                .collect(),
            positions: AtomicU64::new(0),
            calls: AtomicU32::new(0),
            dropped: AtomicU32::new(0),
            contended: AtomicU32::new(0),
            oversized: AtomicU32::new(0),
            max_message: AtomicU32::new(0),
            reported: AtomicU32::new(0),
            reported_drops: AtomicU32::new(0),
        }
    }
    // The same atomic decision validates BOTH occupancy and the tail being
    // reserved. A producer paused across a whole u32 lap cannot use an old
    // head with a newly matching tail to overwrite an occupied slot.
    fn claim(&self, observed: u64) -> std::result::Result<u32, ClaimError> {
        let head = observed as u32;
        let tail = (observed >> 32) as u32;
        if tail.wrapping_sub(head) >= CAPACITY {
            return Err(ClaimError::Full);
        }
        let next = positions(head, tail.wrapping_add(1));
        self.positions
            .compare_exchange(observed, next, AcqRel, Acquire)
            .map(|_| tail)
            .map_err(|_| ClaimError::Changed)
    }
    // Multiple native callers; bounded reservation attempts, no OS call,
    // allocation, lock, yield or wait for either the UI or another producer.
    // Like the original successful close, return zero even on a rejected send.
    unsafe fn send(&self, bytes: *const c_void, count: usize) -> i32 {
        self.calls.fetch_add(1, Relaxed);
        self.max_message
            .fetch_max(count.min(u32::MAX as usize) as u32, Relaxed);
        if count == 0 {
            return 0;
        }
        if count > MESSAGE || bytes.is_null() {
            self.oversized.fetch_add(1, Relaxed);
            self.dropped.fetch_add(1, Relaxed);
            return 0;
        }
        for _ in 0..32 {
            let tail = match self.claim(self.positions.load(Acquire)) {
                Ok(tail) => tail,
                Err(ClaimError::Full) => {
                    self.dropped.fetch_add(1, Relaxed);
                    return 0;
                }
                Err(ClaimError::Changed) => continue,
            };
            let slot = &self.slots[(tail % CAPACITY) as usize];
            let message = &mut *slot.message.get();
            message.len = count;
            std::ptr::copy_nonoverlapping(bytes.cast::<u8>(), message.bytes.as_mut_ptr(), count);
            slot.ready.store(true, Release);
            return 0;
        }
        self.contended.fetch_add(1, Relaxed);
        self.dropped.fetch_add(1, Relaxed);
        0
    }
}
/// One consumer, owned by Engine's existing serialized UI caller. Pending bytes
/// retain their position on FIFO backpressure, including an interrupted write.
pub(super) struct Consumer {
    writer: Arc<Writer>,
    file: File,
    pending: Option<(Message, usize)>,
}
impl Consumer {
    fn new(reader: &File, writer: Arc<Writer>) -> Result<Self> {
        let flags = unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_GETFL) };
        if !reader
            .metadata()
            .map_err(|e| e.to_string())?
            .file_type()
            .is_fifo()
            || flags < 0
            || flags & libc::O_NONBLOCK == 0
            || flags & libc::O_ACCMODE == libc::O_RDONLY
        {
            return Err("GUI consumer requires the host's nonblocking FIFO".into());
        }
        Ok(Self {
            writer,
            file: reader.try_clone().map_err(|e| e.to_string())?,
            pending: None,
        })
    }
    // Only called by this sole consumer; a later published message cannot pass
    // an earlier reserved one. Copy before releasing head, including at wrap.
    fn pop(&mut self) -> Option<Message> {
        let head = self.writer.positions.load(Relaxed) as u32;
        let slot = &self.writer.slots[(head % CAPACITY) as usize];
        if !slot.ready.load(Acquire) {
            return None;
        }
        let message = unsafe { *slot.message.get() };
        slot.ready.store(false, Relaxed);
        let mut observed = self.writer.positions.load(Relaxed);
        loop {
            // Only this consumer changes head. Producers may advance tail.
            debug_assert_eq!(observed as u32, head);
            let next = positions(head.wrapping_add(1), (observed >> 32) as u32);
            match self
                .writer
                .positions
                .compare_exchange(observed, next, Release, Relaxed)
            {
                Ok(_) => break,
                Err(current) => observed = current,
            }
        }
        Some(message)
    }
    pub(super) fn flush(&mut self) -> Result<()> {
        for _ in 0..CAPACITY {
            if self.pending.is_none() {
                self.pending = self.pop().map(|m| (m, 0));
            }
            let Some((message, offset)) = &mut self.pending else {
                break;
            };
            match self.file.write(&message.bytes[*offset..message.len]) {
                Ok(0) => return Err("GUI FIFO made no write progress".into()),
                Ok(n) => {
                    *offset += n;
                    if *offset == message.len {
                        self.pending = None;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }
}
unsafe extern "C" fn send(bytes: *const c_void, count: usize) -> i32 {
    WRITER.get().map_or(-1, |w| w.send(bytes, count))
}
pub(super) struct Prepared {
    slot: *mut Send,
}
pub(super) unsafe fn prepare(lib: &libloading::Library) -> Result<Prepared> {
    let original: Send = *lib.get(b"send_msg2gui\0").map_err(|e| e.to_string())?;
    let base = (original as usize)
        .checked_sub(0x10380)
        .ok_or("Invalid GUI writer base")?;
    let slot = (base + 0x1b6640) as *mut Send;
    if slot.read() as usize != original as usize || WRITER.get().is_some() {
        return Err("GUI writer slot differs from pinned3.4.4".into());
    }
    Ok(Prepared { slot })
}
impl Prepared {
    /// Prepare storage/FIFO before synthesis. The original engine keeps its
    /// byte protocol; the original UI FIFO reader/parser remains the consumer.
    pub(super) unsafe fn install(self, reader: &File) -> Result<Consumer> {
        let writer = Arc::new(Writer::new());
        let consumer = Consumer::new(reader, writer.clone())?;
        WRITER
            .set(writer)
            .map_err(|_| "GUI writer already installed")?;
        self.slot.write(send);
        eprintln!("[gr1-gui-pipe] bounded native inbox installed; UI owns FIFO writes");
        Ok(consumer)
    }
}
/// Only the UI consumer reports counters; never native emitting callbacks.
pub(super) fn trace() {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var("GR1_UI_TRACE").as_deref() == Ok("1")) {
        return;
    }
    if let Some(w) = WRITER.get() {
        let calls = w.calls.load(Relaxed);
        let dropped = w.dropped.load(Relaxed);
        if calls.wrapping_sub(w.reported.load(Relaxed)) >= 512
            || dropped != w.reported_drops.load(Relaxed)
        {
            w.reported.store(calls, Relaxed);
            w.reported_drops.store(dropped, Relaxed);
            eprintln!("[gr1-gui-pipe] calls={calls} dropped={dropped} contended={} oversized={} max_message={}", w.contended.load(Relaxed),w.oversized.load(Relaxed),w.max_message.load(Relaxed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, os::fd::FromRawFd};
    fn pair() -> (File, File, Arc<Writer>, Consumer) {
        let mut fds = [-1; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        for fd in fds {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            assert_eq!(
                unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
                0
            );
        }
        let (reader, output) = unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) };
        let writer = Arc::new(Writer::new());
        let consumer = Consumer::new(&output, writer.clone()).unwrap();
        (reader, output, writer, consumer)
    }
    #[test]
    fn ui_forwarder_preserves_native_bytes_parser_and_descriptor_lifetime() {
        let (mut reader, output, writer, mut consumer) = pair();
        drop(output);
        let bytes = [7, 0, 21, 5, b'P', b'i', b't', b'c', b'h', 5, 255, 14, 0];
        assert_eq!(
            unsafe { writer.send(bytes.as_ptr().cast(), bytes.len()) },
            0
        );
        // Native send only queues. The existing UI owns every FIFO write.
        assert_eq!(
            reader.read(&mut [0; 13]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        consumer.flush().unwrap();
        let mut actual = [0; 13];
        reader.read_exact(&mut actual).unwrap();
        assert_eq!(actual, bytes);
        let decoded = super::super::native::frames(&mut actual.to_vec());
        assert_eq!(
            decoded
                .iter()
                .map(|e| (e.action, e.value, e.text.as_deref()))
                .collect::<Vec<_>>(),
            vec![
                (7, 0, None),
                (21, 5, Some("Pitch")),
                (5, 255, None),
                (14, 0, None)
            ]
        );
        assert_eq!(writer.calls.load(Relaxed), 1);
        assert_eq!(writer.dropped.load(Relaxed), 0);
    }
    #[test]
    fn concurrent_native_messages_remain_whole_and_ordered_per_producer() {
        let (mut reader, _output, writer, mut consumer) = pair();
        let threads: Vec<_> = (0..4)
            .map(|producer| {
                let writer = writer.clone();
                std::thread::spawn(move || {
                    for n in 0..32 {
                        let bytes = [23, 4, b'A' + producer, b'0' + n / 10, b'0' + n % 10, b'!'];
                        assert_eq!(
                            unsafe { writer.send(bytes.as_ptr().cast(), bytes.len()) },
                            0
                        );
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        consumer.flush().unwrap();
        let mut bytes = [0; 768];
        reader.read_exact(&mut bytes).unwrap();
        let mut next = [0; 4];
        for frame in bytes.chunks_exact(6) {
            assert_eq!(&frame[..2], &[23, 4]);
            let producer = (frame[2] - b'A') as usize;
            assert!(producer < 4);
            assert_eq!((frame[3] - b'0') * 10 + frame[4] - b'0', next[producer]);
            assert_eq!(frame[5], b'!');
            next[producer] += 1;
        }
        assert_eq!(next, [32; 4]);
        assert_eq!(writer.dropped.load(Relaxed), 0);
    }
    #[test]
    fn concurrent_producers_and_ui_consumer_preserve_order_across_reuse() {
        let (mut reader, _output, writer, mut consumer) = pair();
        writer
            .positions
            .store(positions(u32::MAX - 1023, u32::MAX - 1023), Relaxed);
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let threads: Vec<_> = (0..2)
            .map(|producer| {
                let writer = writer.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    for block in 0..100u16 {
                        for n in 0..16u16 {
                            let seq = block * 16 + n;
                            let bytes = [23, 3, producer, seq as u8, (seq >> 8) as u8];
                            unsafe {
                                writer.send(bytes.as_ptr().cast(), bytes.len());
                            }
                        }
                        barrier.wait();
                    }
                })
            })
            .collect();
        let mut next = [0u16; 2];
        let mut pending = Vec::new();
        let mut received = 0;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for block in 0..100 {
            while received < (block + 1) * 32 {
                assert!(std::time::Instant::now() < deadline, "inbox lost progress");
                consumer.flush().unwrap();
                let mut bytes = [0; 4096];
                match reader.read(&mut bytes) {
                    Ok(n) => pending.extend_from_slice(&bytes[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::yield_now()
                    }
                    Err(e) => panic!("{e}"),
                }
                while pending.len() >= 5 {
                    let frame = &pending[..5];
                    assert_eq!(&frame[..2], &[23, 3]);
                    let producer = frame[2] as usize;
                    assert!(producer < 2);
                    let seq = u16::from_le_bytes([frame[3], frame[4]]);
                    assert_eq!(seq, next[producer]);
                    next[producer] += 1;
                    received += 1;
                    pending.drain(..5);
                }
            }
            barrier.wait();
        }
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(next, [1600; 2]);
        assert!(pending.is_empty());
        assert_eq!(writer.dropped.load(Relaxed), 0);
    }
    #[test]
    fn full_fifo_never_blocks_native_send_and_ui_retries_exact_pending_bytes() {
        let (mut reader, output, writer, mut consumer) = pair();
        let fill = [0; 512];
        while unsafe { libc::write(output.as_raw_fd(), fill.as_ptr().cast(), fill.len()) } > 0 {}
        let frame = [7, 0];
        assert_eq!(
            unsafe { writer.send(frame.as_ptr().cast(), frame.len()) },
            0
        );
        consumer.flush().unwrap();
        assert!(consumer.pending.is_some());
        assert_eq!(writer.dropped.load(Relaxed), 0);
        let mut bytes = [0; 4096];
        while reader.read(&mut bytes).is_ok_and(|n| n > 0) {}
        consumer.flush().unwrap();
        let mut actual = [0; 2];
        reader.read_exact(&mut actual).unwrap();
        assert_eq!(actual, frame);
        assert!(consumer.pending.is_none());
    }
    #[test]
    fn full_inbox_rejects_whole_messages_then_recovers_after_ui_drain() {
        let (mut reader, _output, writer, mut consumer) = pair();
        for n in 0..CAPACITY + 1 {
            let bytes = [23, 2, (n >> 8) as u8, n as u8];
            unsafe {
                writer.send(bytes.as_ptr().cast(), bytes.len());
            }
        }
        assert_eq!(writer.dropped.load(Relaxed), 1);
        consumer.flush().unwrap();
        let mut actual = vec![0; CAPACITY as usize * 4];
        reader.read_exact(&mut actual).unwrap();
        for (n, frame) in actual.chunks_exact(4).enumerate() {
            assert_eq!(frame, [23, 2, (n >> 8) as u8, n as u8]);
        }
        unsafe {
            writer.send([14, 0].as_ptr().cast(), 2);
        }
        consumer.flush().unwrap();
        let mut last = [0; 2];
        reader.read_exact(&mut last).unwrap();
        assert_eq!(last, [14, 0]);
        assert_eq!(writer.dropped.load(Relaxed), 1);
    }
    #[test]
    fn reserved_earlier_message_holds_ui_order_without_blocking_other_producers() {
        let (_reader, _output, writer, mut consumer) = pair();
        // Model a native producer descheduled immediately after reservation.
        writer.positions.store(positions(0, 1), Relaxed);
        unsafe {
            writer.send([14, 0].as_ptr().cast(), 2);
        }
        assert!(consumer.pop().is_none());
        let slot = &writer.slots[0];
        unsafe {
            let message = &mut *slot.message.get();
            message.len = 2;
            message.bytes[..2].copy_from_slice(&[7, 0]);
        }
        slot.ready.store(true, Release);
        let first = consumer.pop().unwrap();
        let second = consumer.pop().unwrap();
        assert_eq!(&first.bytes[..first.len], &[7, 0]);
        assert_eq!(&second.bytes[..second.len], &[14, 0]);
        assert!(consumer.pop().is_none());
    }
    #[test]
    fn stale_pre_wrap_reservation_cannot_overwrite_a_full_inbox() {
        let (_reader, _output, writer, mut consumer) = pair();
        let stale = writer.positions.load(Acquire);
        // The producer has checked an empty head=tail=0 and is descheduled.
        // Other producers/consumer run one full tail lap and leave it full.
        let head = 0u32.wrapping_sub(CAPACITY);
        writer.positions.store(positions(head, 0), Release);
        for n in 0..CAPACITY {
            let slot = &writer.slots[(head.wrapping_add(n) % CAPACITY) as usize];
            unsafe {
                let message = &mut *slot.message.get();
                message.len = 4;
                message.bytes[..4].copy_from_slice(&[23, 2, n as u8, (n >> 8) as u8]);
            }
            slot.ready.store(true, Release);
        }
        assert_eq!(writer.claim(stale), Err(ClaimError::Changed));
        unsafe {
            writer.send([14, 0].as_ptr().cast(), 2);
        }
        assert_eq!(writer.dropped.load(Relaxed), 1);
        for n in 0..CAPACITY {
            let message = consumer.pop().unwrap();
            assert_eq!(
                &message.bytes[..message.len],
                &[23, 2, n as u8, (n >> 8) as u8]
            );
        }
        assert!(consumer.pop().is_none());
    }
    #[test]
    fn inbox_laps_and_u32_wrap_preserve_every_message() {
        let (mut reader, _output, writer, mut consumer) = pair();
        writer
            .positions
            .store(positions(u32::MAX - 15, u32::MAX - 15), Relaxed);
        for block in 0..16 {
            for n in 0..64 {
                let bytes = [23, 2, block, n];
                unsafe {
                    writer.send(bytes.as_ptr().cast(), 4);
                }
            }
            consumer.flush().unwrap();
            let mut actual = [0; 256];
            reader.read_exact(&mut actual).unwrap();
            for (n, frame) in actual.chunks_exact(4).enumerate() {
                assert_eq!(frame, [23, 2, block, n as u8]);
            }
        }
        assert_eq!(writer.dropped.load(Relaxed), 0);
    }
    #[test]
    fn complete_maximum_message_and_empty_send_preserve_the_byte_contract() {
        let (mut reader, _output, writer, mut consumer) = pair();
        let bytes = [0x5a; MESSAGE];
        unsafe {
            writer.send(std::ptr::null(), 0);
            writer.send(bytes.as_ptr().cast(), bytes.len());
        }
        consumer.flush().unwrap();
        let mut actual = [0; MESSAGE];
        reader.read_exact(&mut actual).unwrap();
        assert_eq!(actual, bytes);
        unsafe {
            writer.send(bytes.as_ptr().cast(), MESSAGE + 1);
        }
        assert_eq!(writer.oversized.load(Relaxed), 1);
        assert_eq!(writer.dropped.load(Relaxed), 1);
        assert_eq!(writer.calls.load(Relaxed), 3);
    }
}
