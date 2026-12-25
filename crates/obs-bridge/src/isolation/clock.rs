//! The muxer sees this callback immediately before each encoded packet.
//! Only scalar counters cross the interleave mutex. No allocation, disk I/O,
//! Rust locks, UI work, native calls or media bytes in the callback.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

type Handler = Option<
    unsafe extern "C" fn(
        *mut ffi::obs_output_t,
        *mut ffi::encoder_packet,
        *mut ffi::encoder_packet_time,
        *mut c_void,
    ),
>;
type Disconnect = unsafe extern "C" fn(*mut ffi::obs_output_t, Handler, *mut c_void);

#[derive(Default)]
struct Clock {
    first_ns: AtomicU64,
    max_pts_ns: AtomicU64,
    latest_ns: AtomicU64,
    count: AtomicU64,
    invalid: AtomicU64,
}

impl Clock {
    fn packet(&self, pts: i64, num: i32, den: i32, cts: u64, dts_us: i64) {
        if pts < 0 || num <= 0 || den <= 0 || (cts == 0 && dts_us <= 0) {
            self.invalid.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // libobs advances cur_pts by timebase_num. Match packet_dts_usec
        // and obs-ffmpeg's packet_pts_usec. Multiplying by num again would
        // stretch a 30000/1001 take by a factor of 1001.
        let elapsed = (pts as u128 * 1_000_000_000u128 / den as u128).min(u64::MAX as u128) as u64;
        // CTS is libobs composition time in os_gettime_ns units. Old encoders
        // without packet timings still report the first video sys_dts_usec.
        let stamp = if cts > 0 {
            cts
        } else {
            (dts_us as u64).saturating_mul(1000)
        };
        let origin = if cts > 0 {
            stamp.saturating_sub(elapsed)
        } else {
            stamp
        };
        if origin > 0 {
            let _ = self
                .first_ns
                .compare_exchange(0, origin, Ordering::Release, Ordering::Relaxed);
        }
        self.max_pts_ns.fetch_max(elapsed, Ordering::Relaxed);
        self.latest_ns.fetch_max(stamp, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Release);
    }
    fn read(&self) -> Samples {
        Samples {
            count: self.count.load(Ordering::Acquire),
            first: self.first_ns.load(Ordering::Acquire),
            last: self.latest_ns.load(Ordering::Relaxed),
            pts: self.max_pts_ns.load(Ordering::Relaxed),
            invalid: self.invalid.load(Ordering::Relaxed),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::native) struct Samples {
    pub(super) first: u64,
    pub(super) last: u64,
    pub(super) pts: u64,
    pub(super) count: u64,
    pub(super) invalid: u64,
}

impl Samples {
    pub(super) fn valid(self) -> bool {
        self.first > 0 && self.count > 0 && self.last >= self.first && self.pts < 86_400_000_000_000
    }
    pub(super) fn span_ns(self, step: u64) -> u64 {
        self.pts.saturating_add(step)
    }
    pub(super) fn gaps(self, rate: Rate) -> u64 {
        rate.frame_at(self.pts)
            .saturating_add(1)
            .saturating_sub(self.count)
    }
}

unsafe extern "C" fn observe(
    _: *mut ffi::obs_output_t,
    packet: *mut ffi::encoder_packet,
    timing: *mut ffi::encoder_packet_time,
    param: *mut c_void,
) {
    if packet.is_null() || param.is_null() {
        return;
    }
    // SAFETY: libobs owns both packet values for this synchronous call only.
    // The mutex shared with remove_packet_callback keeps Clock alive.
    let p = unsafe { &*packet };
    if p.type_ != ffi::OBS_ENCODER_VIDEO || p.track_idx != 0 {
        return;
    }
    let cts = unsafe { timing.as_ref() }.map(|t| t.cts).unwrap_or(0);
    unsafe { &*param.cast::<Clock>() }.packet(
        p.pts,
        p.timebase_num,
        p.timebase_den,
        cts,
        p.sys_dts_usec,
    );
}

pub(in crate::native) struct Observer {
    clock: Box<Clock>,
    raw: *mut ffi::obs_output_t,
    off: Disconnect,
}
impl Observer {
    pub(super) fn attach(output: &Output) -> Result<Self> {
        let on = optional!(output.lib, obs_output_add_packet_callback);
        let off = optional!(output.lib, obs_output_remove_packet_callback);
        let guard = Self {
            clock: Box::default(),
            raw: output.raw,
            off,
        };
        unsafe { on(guard.raw, Some(observe), guard.data()) };
        Ok(guard)
    }
    fn data(&self) -> *mut c_void {
        ptr::from_ref(self.clock.as_ref()).cast_mut().cast()
    }
    pub(super) fn read(&self) -> Samples {
        self.clock.read()
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        // This observer is a field of Output and is disconnected by Output::drop
        // before releasing that output. No unowned pointer escapes the session.
        unsafe { (self.off)(self.raw, Some(observe), self.data()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fps(num: u32, den: u32) -> Rate {
        Rate {
            base: [640, 360],
            width: 640,
            height: 360,
            num,
            den,
        }
    }

    #[test]
    fn isolated_full_day_frame_indices_use_the_original_ratio() {
        for rate in [
            fps(24000, 1001),
            fps(30000, 1001),
            fps(60000, 1001),
            fps(240, 1),
        ] {
            let frames = 86_399u64 * rate.num as u64 / rate.den as u64;
            for n in [1, 100, frames / 2, frames - 1, frames] {
                let stamp = rate.time_ns(n);
                assert_eq!(rate.frame_at(stamp), n);
                assert_eq!(rate.frame_at(stamp - rate.step() / 3), n);
                assert_eq!(rate.frame_at(stamp + rate.step() / 3), n);
                assert_eq!(
                    Samples {
                        pts: stamp,
                        count: n + 1,
                        ..Samples::default()
                    }
                    .gaps(rate),
                    0
                );
            }
        }
    }

    #[test]
    fn isolated_packet_clock_uses_first_composition_and_reordered_pts() {
        let c = Clock::default();
        for n in [0, 3, 1, 2] {
            c.packet(n, 1, 30, 7_000_000_000 + n as u64 * 1_000_000_000 / 30, 1);
        }
        let s = c.read();
        assert!(s.valid());
        assert_eq!(
            (s.first, s.last, s.count),
            (7_000_000_000, 7_100_000_000, 4)
        );
        assert_eq!(s.gaps(fps(30, 1)), 0);
        assert_eq!(s.span_ns(33_333_333), 133_333_333);
        c.packet(5, 1, 30, 7_166_666_666, 1);
        assert_eq!(c.read().gaps(fps(30, 1)), 1);
    }

    #[test]
    fn isolated_packet_clock_preserves_ntsc_and_reordered_pictures() {
        let c = Clock::default();
        for pts in [0, 3003, 1001, 2002] {
            c.packet(
                pts,
                1001,
                30000,
                5_000_000_000 + pts as u64 * 1_000_000_000 / 30000,
                1,
            );
        }
        let s = c.read();
        assert_eq!(
            (s.first, s.pts, s.last),
            (5_000_000_000, 100_100_000, 5_100_100_000)
        );
        assert_eq!(s.gaps(fps(30000, 1001)), 0);
        assert_eq!(s.span_ns(33_366_667), 133_466_667);
    }

    #[test]
    fn isolated_packet_clock_never_fabricates_an_epoch() {
        let c = Clock::default();
        c.packet(0, 1, 0, 0, 0);
        c.packet(0, 1, 30, 0, 0);
        assert!(!c.read().valid());
        c.packet(0, 1, 30, 0, 12_345_678);
        let s = c.read();
        assert_eq!(s.first, 12_345_678_000);
        assert_eq!(s.invalid, 2);
    }
}
