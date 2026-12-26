//! Sound levels, sent by the sound engine for every packet it gets.
//!
//! The engine calls [`SoundTap::feed`] on its own thread, about every 10 ms for
//! a microphone. The packet is reduced to its true lowest and highest sample
//! per [`STEP`] and put into a queue that never waits. Nobody asks for a level:
//! whoever shows them waits on the queue. A full queue loses the picture of the
//! sound, never the sound.
use libobs_sys as ffi;
use std::{
    collections::BTreeMap,
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Samples in one column: 400 columns a second, so a 10 ms packet is exactly four.
pub const STEP: usize = 120;
/// The engine always runs at this rate, in stereo (`LibObsBackend::load`).
pub const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const COLUMNS: usize = 16;
const QUEUE: usize = 1024;
/// The microphone test is not part of a scene. It has this name.
pub const MIC_TEST: &str = "mic-test";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundBlock {
    pub slot: u16,
    pub muted: bool,
    /// A sample reached -0.1 dBFS.
    pub clipped: bool,
    /// When the engine got the end of this packet, in milliseconds since 1970.
    pub at_ms: f64,
    count: u8,
    columns: [[i16; 2]; COLUMNS],
}
impl SoundBlock {
    fn new(slot: u16, muted: bool, at_ms: f64) -> Self {
        Self {
            slot,
            muted,
            clipped: false,
            at_ms,
            count: 0,
            columns: [[0; 2]; COLUMNS],
        }
    }
    /// Lowest and highest sample of each step, oldest first.
    pub fn columns(&self) -> &[[i16; 2]] {
        &self.columns[..self.count as usize]
    }
}

/// The queue between the engine and the one thread that hands the blocks out.
pub struct SoundLevels {
    sender: SyncSender<SoundBlock>,
    receiver: Mutex<Option<Receiver<SoundBlock>>>,
    names: Mutex<BTreeMap<u16, String>>,
    changed: AtomicU64,
    wanted: AtomicBool,
    next: AtomicU16,
    lost: AtomicU64,
}
impl Default for SoundLevels {
    fn default() -> Self {
        let (sender, receiver) = sync_channel(QUEUE);
        Self {
            sender,
            receiver: Mutex::new(Some(receiver)),
            names: Mutex::default(),
            changed: AtomicU64::new(1),
            wanted: AtomicBool::new(false),
            next: AtomicU16::new(1),
            lost: AtomicU64::new(0),
        }
    }
}
impl SoundLevels {
    /// Only one thread can take the blocks out. It gets this once.
    pub fn take_blocks(&self) -> Option<Receiver<SoundBlock>> {
        self.receiver.lock().ok()?.take()
    }
    /// Without anybody looking, the engine does no work for this at all.
    pub fn want(&self, wanted: bool) {
        self.wanted.store(wanted, Ordering::Release);
    }
    pub fn wanted(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }
    /// Counts up whenever [`Self::names`] has something new.
    pub fn revision(&self) -> u64 {
        self.changed.load(Ordering::Acquire)
    }
    pub fn names(&self) -> BTreeMap<u16, String> {
        self.names.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    /// Blocks that did not fit into the queue.
    pub fn lost(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }
    /// Lets the thread that waits for blocks look around, for example to stop.
    pub fn nudge(&self) {
        let _ = self.sender.try_send(SoundBlock::new(0, false, 0.));
    }
    fn send(&self, block: SoundBlock) {
        if self.sender.try_send(block).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn enter(&self, id: &str) -> u16 {
        let mut names = self.names.lock().unwrap_or_else(|p| p.into_inner());
        // Zero is the nudge. A number comes back only after 65,535 others, when no old block is left.
        let slot = loop {
            let slot = self.next.fetch_add(1, Ordering::Relaxed);
            if slot != 0 && !names.contains_key(&slot) {
                break slot;
            }
        };
        names.insert(slot, id.into());
        self.changed.fetch_add(1, Ordering::Release);
        slot
    }
    fn leave(&self, slot: u16) {
        let mut names = self.names.lock().unwrap_or_else(|p| p.into_inner());
        names.remove(&slot);
        self.changed.fetch_add(1, Ordering::Release);
    }
}

/// When the sound of a source was heard. Packets carry a stamp of their own clock.
/// Sound that a busy PC hands over late, several packets at once, belongs where its
/// stamp says, and a pause in the stamps is a pause. The engine draws the same line.
#[derive(Default)]
struct Clock {
    /// The stamp the next packet has if nothing is missing, in nanoseconds.
    next: u64,
    /// The end of the last packet by the clock of the PC, in milliseconds.
    end: f64,
    /// How late packets are at least, lately. The clock of a device is not the clock of the PC.
    late: f64,
    /// When the last packet came.
    came: f64,
}
/// `TS_SMOOTHING_THRESHOLD` of the engine.
const BELONGS_NS: u64 = 70_000_000;
impl Clock {
    /// The end of this packet by the clock of the PC.
    fn end(&mut self, stamp: u64, frames: usize, now: f64) -> f64 {
        let long = frames as f64 * 1000. / RATE as f64;
        let goes_on = stamp != 0 && self.next != 0 && stamp.abs_diff(self.next) < BELONGS_NS;
        let late = now - self.end - long;
        if goes_on && (0. ..5000.).contains(&late) {
            // Grows over a second of real time, so not by many packets at once.
            let share = (now - self.came).clamp(0., long) / 1000.;
            self.late = if late < self.late { late } else { self.late + (late - self.late) * share };
            self.end += long + self.late * 0.02;
        } else {
            self.late = 0.;
            self.end = now;
        }
        self.came = now;
        // A broken stamp of a device must never stop the engine's thread.
        let from = if goes_on { self.next } else { stamp };
        self.next = from.saturating_add(frames as u64 * 1_000_000_000 / RATE as u64);
        self.end
    }
}

/// The step that is not full yet. It goes on with the next packet.
#[derive(Clone, Copy)]
struct Partial {
    low: f32,
    high: f32,
    count: usize,
}
impl Default for Partial {
    fn default() -> Self {
        Self {
            low: f32::INFINITY,
            high: f32::NEG_INFINITY,
            count: 0,
        }
    }
}

/// One source on its way into the queue.
pub struct SoundTap {
    levels: Arc<SoundLevels>,
    slot: u16,
    volume: AtomicU32,
    muted: Arc<AtomicBool>,
    partial: Mutex<(Partial, Clock)>,
}
impl SoundTap {
    pub fn new(levels: Arc<SoundLevels>, id: &str, volume: f32, muted: Arc<AtomicBool>) -> Self {
        let slot = levels.enter(id);
        Self {
            levels,
            slot,
            volume: AtomicU32::new(volume.to_bits()),
            muted,
            partial: Mutex::default(),
        }
    }
    pub fn set_volume(&self, volume: f32) {
        self.volume.store(volume.to_bits(), Ordering::Release);
    }
    /// Never waits, asks for memory or calls the engine.
    /// `stamp` is the time of the first sample by the clock of the source, in nanoseconds.
    pub fn feed(&self, channels: &[&[f32]], muted: bool, stamp: u64) {
        if !self.levels.wanted() {
            return;
        }
        // The engine calls this for one packet of a source at a time, so the lock is always free.
        let Ok(mut held) = self.partial.try_lock() else {
            return;
        };
        let (partial, clock) = &mut *held;
        let volume = f32::from_bits(self.volume.load(Ordering::Acquire));
        let muted = muted || self.muted.load(Ordering::Acquire);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0., |d| d.as_secs_f64() * 1000.);
        let frames = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        if frames == 0 {
            return;
        }
        let heard = clock.end(stamp, frames, now);
        // A long packet from a film becomes several blocks, each with its own time.
        let time = |rest: usize| heard - rest as f64 * 1000. / RATE as f64;
        let mut block = SoundBlock::new(self.slot, muted, heard);
        let mut at = 0;
        while at < frames {
            let end = frames.min(at + STEP - partial.count);
            for channel in channels {
                for sample in &channel[at..end] {
                    // min and max leave out what is not a number.
                    partial.low = partial.low.min(*sample);
                    partial.high = partial.high.max(*sample);
                }
            }
            partial.count += end - at;
            at = end;
            if partial.count < STEP {
                break;
            }
            // Nothing but broken samples is silence.
            let (low, high) = if partial.low > partial.high {
                (0, 0)
            } else {
                (whole(partial.low * volume), whole(partial.high * volume))
            };
            *partial = Partial::default();
            block.clipped |= low.abs().max(high.abs()) >= CLIP;
            block.columns[block.count as usize] = [low, high];
            block.count += 1;
            if block.count as usize == COLUMNS {
                block.at_ms = time(frames - at);
                self.levels.send(block);
                block = SoundBlock::new(self.slot, muted, heard);
            }
        }
        if block.count > 0 {
            self.levels.send(block);
        }
    }
}
impl Drop for SoundTap {
    fn drop(&mut self) {
        self.levels.leave(self.slot);
    }
}
/// -0.1 dBFS, the same border as the meter in the program.
const CLIP: i16 = 32_392;
fn whole(sample: f32) -> i16 {
    if sample.is_finite() {
        (sample.clamp(-1., 1.) * 32_767.) as i16
    } else if sample == f32::INFINITY {
        32_767
    } else if sample == f32::NEG_INFINITY {
        -32_767
    } else {
        0
    }
}

/// # Safety
/// `param` is a live [`SoundTap`], and each channel that is not null has `frames` samples.
unsafe extern "C" fn sound_arrived(
    param: *mut c_void,
    _source: *mut ffi::obs_source_t,
    data: *const ffi::audio_data,
    muted: bool,
) {
    let (Some(tap), Some(data)) = (unsafe { param.cast::<SoundTap>().as_ref() }, unsafe {
        data.as_ref()
    }) else {
        return;
    };
    let mut channels: [&[f32]; CHANNELS] = [&[]; CHANNELS];
    let mut count = 0;
    for plane in data.data.iter().take(CHANNELS).filter(|p| !p.is_null()) {
        channels[count] =
            unsafe { std::slice::from_raw_parts(plane.cast::<f32>(), data.frames as usize) };
        count += 1;
    }
    tap.feed(&channels[..count], muted, data.timestamp);
}

/// A tap on a source of the engine, right where a packet arrives.
pub(crate) struct SourceTap {
    lib: Arc<ffi::ObsLibrary>,
    source: *mut ffi::obs_source_t,
    remove: unsafe extern "C" fn(
        *mut ffi::obs_source_t,
        ffi::obs_source_audio_capture_t,
        *mut c_void,
    ),
    tap: Box<SoundTap>,
}
impl SourceTap {
    /// `None` when this engine cannot hand out packets. The slower meter stays.
    pub(crate) fn new(
        lib: Arc<ffi::ObsLibrary>,
        source: *mut ffi::obs_source_t,
        id: &str,
        levels: &Arc<SoundLevels>,
        muted: Arc<AtomicBool>,
    ) -> Option<Self> {
        let add = lib.optional.obs_source_add_audio_capture_callback?;
        let remove = lib.optional.obs_source_remove_audio_capture_callback?;
        // The callback must be taken off a living source, whatever the order the owner lets go in.
        let source = unsafe { (lib.optional.obs_source_get_ref?)(source) };
        if source.is_null() {
            return None;
        }
        let volume = lib
            .optional
            .obs_source_get_volume
            .map_or(1., |volume| unsafe { volume(source) });
        let tap = Box::new(SoundTap::new(levels.clone(), id, volume, muted));
        let param = (&raw const *tap).cast_mut().cast();
        unsafe { add(source, Some(sound_arrived), param) };
        Some(Self {
            lib,
            source,
            remove,
            tap,
        })
    }
    pub(crate) fn set_volume(&self, volume: f32) {
        self.tap.set_volume(volume);
    }
}
impl Drop for SourceTap {
    fn drop(&mut self) {
        let param = (&raw const *self.tap).cast_mut().cast();
        // Removal waits for a callback that is running, then nothing holds the tap any more.
        unsafe {
            (self.remove)(self.source, Some(sound_arrived), param);
            (self.lib.obs_source_release)(self.source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    fn setup(volume: f32) -> (Arc<SoundLevels>, Receiver<SoundBlock>, SoundTap) {
        let levels = Arc::new(SoundLevels::default());
        let blocks = levels.take_blocks().unwrap();
        let tap = SoundTap::new(levels.clone(), "mic", volume, Arc::default());
        levels.want(true);
        (levels, blocks, tap)
    }
    fn arrive(tap: &SoundTap, left: &mut [f32], right: Option<&mut [f32]>, muted: bool) {
        let mut data = ffi::audio_data {
            data: [ptr::null_mut(); 8],
            frames: left.len() as u32,
            timestamp: 0,
        };
        data.data[0] = left.as_mut_ptr().cast();
        if let Some(right) = right {
            assert_eq!(left.len(), right.len());
            data.data[1] = right.as_mut_ptr().cast();
        }
        unsafe { sound_arrived((&raw const *tap).cast_mut().cast(), ptr::null_mut(), &data, muted) }
    }

    #[test]
    fn a_packet_becomes_its_true_lowest_and_highest_samples_of_both_channels() {
        let (_, blocks, tap) = setup(1.);
        let (mut left, mut right) = (vec![0.; 480], vec![0.; 480]);
        left[0] = 0.5;
        right[119] = -0.25;
        left[120] = -0.75;
        right[479] = 0.125;
        arrive(&tap, &mut left, Some(&mut right), false);
        let block = blocks.try_recv().unwrap();
        assert_eq!(
            block.columns(),
            [[-8191, 16383], [-24575, 0], [0, 0], [0, 4095]]
        );
        assert!(!block.muted && !block.clipped && block.at_ms > 1.7e12);
        assert!(blocks.try_recv().is_err(), "one packet, one block");
    }
    #[test]
    fn a_step_goes_on_with_the_next_packet() {
        let (_, blocks, tap) = setup(1.);
        arrive(&tap, &mut [0.5; 100], None, false);
        assert!(blocks.try_recv().is_err());
        arrive(&tap, &mut [-0.5; 40], None, false);
        assert_eq!(blocks.try_recv().unwrap().columns(), [[-16383, 16383]]);
        arrive(&tap, &mut [0.; 100], None, false);
        assert_eq!(
            blocks.try_recv().unwrap().columns(),
            [[-16383, 0]],
            "the 20 left over samples come first"
        );
    }
    #[test]
    fn a_long_packet_is_split_and_keeps_its_time() {
        let (_, blocks, tap) = setup(1.);
        arrive(&tap, &mut [0.1; STEP * 20], None, false);
        let (first, second) = (blocks.try_recv().unwrap(), blocks.try_recv().unwrap());
        assert_eq!((first.columns().len(), second.columns().len()), (16, 4));
        assert!((second.at_ms - first.at_ms - 10.).abs() < 0.01, "four steps are 10 ms");
    }
    #[test]
    fn packets_that_come_late_and_at_once_keep_their_place() {
        let (_, blocks, tap) = setup(1.);
        for packet in 0..30 {
            tap.feed(&[&[0.1; 480]], false, 5_000_000_000 + packet * 10_000_000);
            if packet == 0 {
                std::thread::sleep(std::time::Duration::from_millis(320));
            }
        }
        let times: Vec<f64> = blocks.try_iter().map(|b| b.at_ms).collect();
        assert_eq!(times.len(), 30);
        for pair in times.windows(2) {
            assert!((9.9..10.2).contains(&(pair[1] - pair[0])), "{}", pair[1] - pair[0]);
        }
    }
    #[test]
    fn a_pause_in_the_sound_stays_a_pause_and_nothing_is_heard_before_it_was_made() {
        let mut clock = Clock::default();
        assert_eq!(clock.end(7, 480, 1000.), 1000.);
        assert_eq!(clock.end(300_000_007, 480, 1300.), 1300., "300 ms without a packet");
        assert_eq!(clock.end(310_000_007, 480, 1304.), 1304., "the first one was late");
        // A device that is 1 in 1000 slow, for ten minutes. The wave stays at now.
        let (mut now, mut stamp) = (1304., 310_000_007);
        for _ in 0..60_000 {
            now += 10.01;
            stamp += 10_000_000;
            let end = clock.end(stamp, 480, now);
            assert!((0. ..2.).contains(&(now - end)), "{}", now - end);
        }
        // Without a stamp every packet is heard when it comes.
        let mut clock = Clock::default();
        assert_eq!(clock.end(0, 480, 1000.), 1000.);
        assert_eq!(clock.end(0, 480, 1030.), 1030.);
        // 60 ms that the engine closes, too: soon the wave is at now again.
        let mut clock = Clock::default();
        clock.end(5, 480, 1000.);
        let mut behind = 0.;
        for packet in 1..=300 {
            let now = 1060. + packet as f64 * 10.;
            behind = now - clock.end(5 + packet * 10_000_000, 480, now);
        }
        assert!((0. ..2.).contains(&behind), "{behind}");
    }
    #[test]
    fn volume_mute_and_overload() {
        let (_, blocks, tap) = setup(0.5);
        arrive(&tap, &mut [0.5; STEP], None, true);
        let block = blocks.try_recv().unwrap();
        assert_eq!(block.columns(), [[8191, 8191]]);
        assert!(block.muted);
        tap.set_volume(2.);
        arrive(&tap, &mut [0.5; STEP], None, false);
        let block = blocks.try_recv().unwrap();
        assert!(block.clipped && !block.muted);
        assert_eq!(block.columns(), [[32767, 32767]]);
        tap.muted.store(true, Ordering::Release);
        arrive(&tap, &mut [0.; STEP], None, false);
        assert!(blocks.try_recv().unwrap().muted, "off in the app is muted, too");
    }
    #[test]
    fn broken_samples_and_empty_packets_do_no_harm() {
        let (_, blocks, tap) = setup(1.);
        let mut sound = [f32::NAN; STEP];
        arrive(&tap, &mut sound, None, false);
        assert_eq!(blocks.try_recv().unwrap().columns(), [[0, 0]]);
        sound[3] = 0.25;
        sound[4] = f32::NEG_INFINITY;
        arrive(&tap, &mut sound, None, false);
        assert_eq!(blocks.try_recv().unwrap().columns(), [[-32767, 8191]]);
        arrive(&tap, &mut [], None, false);
        unsafe {
            sound_arrived(ptr::null_mut(), ptr::null_mut(), ptr::null(), false);
            sound_arrived((&raw const tap).cast_mut().cast(), ptr::null_mut(), ptr::null(), false);
            let none = ffi::audio_data { data: [ptr::null_mut(); 8], frames: 480, timestamp: 0 };
            sound_arrived((&raw const tap).cast_mut().cast(), ptr::null_mut(), &none, false);
        }
        assert!(blocks.try_recv().is_err());
    }
    #[test]
    fn a_full_queue_loses_blocks_and_never_waits() {
        let (levels, blocks, tap) = setup(1.);
        for _ in 0..QUEUE + 5 {
            arrive(&tap, &mut [0.; STEP], None, false);
        }
        assert_eq!(levels.lost(), 5);
        assert_eq!(blocks.try_iter().count(), QUEUE);
        arrive(&tap, &mut [0.; STEP], None, false);
        assert!(blocks.try_recv().is_ok(), "and goes on afterwards");
    }
    #[test]
    fn nobody_looking_means_no_work() {
        let (levels, blocks, tap) = setup(1.);
        levels.want(false);
        arrive(&tap, &mut [0.5; 480], None, false);
        assert!(blocks.try_recv().is_err());
    }
    #[test]
    fn a_source_that_goes_and_comes_back_has_a_new_number() {
        let (levels, _blocks, tap) = setup(1.);
        let (first, before) = (tap.slot, levels.revision());
        assert_eq!(levels.names()[&first], "mic");
        drop(tap);
        assert!(levels.names().is_empty() && levels.revision() > before);
        let tap = SoundTap::new(levels.clone(), "mic", 1., Arc::default());
        assert_ne!(tap.slot, first);
        levels.next.store(u16::MAX, Ordering::Relaxed);
        let last = SoundTap::new(levels.clone(), "a", 1., Arc::default());
        let after = SoundTap::new(levels.clone(), "b", 1., Arc::default());
        assert_eq!(last.slot, u16::MAX);
        assert!(after.slot != 0 && after.slot != tap.slot && after.slot != last.slot);
    }
}
