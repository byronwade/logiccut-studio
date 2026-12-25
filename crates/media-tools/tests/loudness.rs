mod common;
use common::*;
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn samples(file: &Path) -> Vec<[f64; 2]> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(file).args(["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
    o.stdout.chunks_exact(8).map(|b| [f32::from_le_bytes(b[..4].try_into().unwrap()) as f64, f32::from_le_bytes(b[4..].try_into().unwrap()) as f64]).collect()
}
/// A separate meter written from the BS.1770 tables, not FFmpeg's.
fn lufs(x: &[[f64; 2]]) -> f64 {
    let stages = [([1.53512485958697, -2.69169618940638, 1.19839281085285], [-1.69065929318241, 0.73248077421585]),
        ([1., -2., 1.], [-1.99004745483398, 0.99007225036621])];
    let mut power = vec![0.; x.len()];
    for ch in [0, 1] {
        let mut y: Vec<f64> = x.iter().map(|s| s[ch]).collect();
        for (b, a) in stages {
            let (mut z1, mut z2) = (0., 0.);
            for v in &mut y {
                let i = *v; let o = b[0] * i + z1;
                z1 = b[1] * i - a[0] * o + z2; z2 = b[2] * i - a[1] * o; *v = o;
            }
        }
        for (p, v) in power.iter_mut().zip(y) { *p += v * v }
    }
    let blocks: Vec<f64> = (0..).map(|i| i * 4800).take_while(|i| i + 19200 <= x.len()).map(|i| power[i..i + 19200].iter().sum::<f64>() / 19200.).collect();
    let db = |p: f64| -0.691 + 10. * p.log10();
    let average = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let loud: Vec<f64> = blocks.into_iter().filter(|p| db(*p) > -70.).collect();
    let gate = db(average(&loud)) - 10.;
    db(average(&loud.into_iter().filter(|p| db(*p) > gate).collect::<Vec<_>>()))
}
/// Peak between samples from an eight-times windowed sinc.
fn peak(x: &[[f64; 2]]) -> f64 {
    let taps: Vec<Vec<f64>> = (0..8).map(|k| (-16..16).map(|n| {
        let t = n as f64 - k as f64 / 8. + 0.;
        let s = if t == 0. { 1. } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
        s * (0.5 + 0.5 * (std::f64::consts::PI * t / 17.).cos())
    }).collect()).collect();
    let mut top = 0f64;
    for i in 16..x.len() - 16 {
        for ch in [0, 1] {
            if x[i][ch].abs() < top * 0.5 { continue }
            for h in &taps { top = top.max(h.iter().enumerate().map(|(n, h)| h * x[i + n - 16][ch]).sum::<f64>().abs()) }
        }
    }
    20. * top.log10()
}
fn picture(file: &Path) -> Vec<u8> {
    Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(file).args(["-map", "0:v:0", "-c", "copy", "-bsf:v", "h264_mp4toannexb", "-f", "h264", "-"]).output().unwrap().stdout
}

const QUIET: &str = "sine=f=220:d=20:r=44100,volume='0.03+0.05*abs(sin(t*2))':eval=frame,aformat=channel_layouts=stereo";
const SPIKY: &str = "anoisesrc=d=20:c=pink:a=0.5:seed=3:r=48000,volume='if(lt(mod(t,1),0.02),1.6,0.09)':eval=frame,aformat=channel_layouts=stereo";

#[test]
fn hits_each_target_by_a_separate_meter() {
    let d = tempfile::tempdir().unwrap();
    for (name, graph) in [("quiet", QUIET), ("spiky", SPIKY)] {
        let src = d.path().join(format!("{name}.mp4"));
        ffmpeg(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=20", "-f", "lavfi", "-i", graph, "-shortest", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "192k"], &src);
        let before = std::fs::read(&src).unwrap();
        for (target, ceiling) in [(-14., -1.), (-16., -1.5), (-23., -2.)] {
            let r = job("loudness", &d.path().join(format!("{name}{target}")), json!({"file": src, "target_lufs": target, "true_peak": ceiling}));
            assert!(r["error"].is_null(), "{name} {target}: {r}");
            let out = r["output"].as_str().unwrap();
            let x = samples(out.as_ref());
            let (l, p) = (lufs(&x), peak(&x));
            println!("{name} target {target}/{ceiling}: {l:.2} LUFS, {p:.2} dBTP, {} in {} passes", r["method"], r["passes"].as_array().unwrap().len());
            assert!((l - target).abs() <= 0.5, "{l}");
            assert!(p <= ceiling + 0.1, "{p}");
            assert_eq!(picture(&src), picture(out.as_ref()), "picture must be copied untouched");
        }
        assert_eq!(before, std::fs::read(&src).unwrap());
    }
}

#[test]
fn refuses_silence_and_bad_settings() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("silent.wav");
    ffmpeg(&["-f", "lavfi", "-i", "anullsrc=d=5"], &src);
    assert!(job("loudness", &d.path().join("a"), json!({"file": src}))["error"].as_str().unwrap().contains("silent"));
    assert!(job("loudness", &d.path().join("b"), json!({"file": src, "target_lufs": "loud"}))["error"].is_string());
    assert!(job("loudness", &d.path().join("c"), json!({"file": src, "audio_track": 3}))["error"].is_string());
    assert!(job("loudness", &d.path().join("d"), json!({"file": src, "audio_track": 0.9}))["error"].as_str().unwrap().contains("whole number"));
}

#[test]
fn loudness_never_replaces_a_master_already_in_the_folder() {
    let d = tempfile::tempdir().unwrap();
    let original = d.path().join("master.wav");
    ffmpeg(&["-f", "lavfi", "-i", TONE], &original);
    let before = fs::read(&original).unwrap();
    let r = job("loudness", d.path(), json!({"file": original}));
    assert!(fs::read(&original).unwrap() == before, "the source was replaced: {r}");
}

#[test]
fn loudness_accepts_prores_mov() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("a.mov");
    movie(&src, &["-c:v", "prores_ks", "-c:a", "pcm_s16le"]);
    let r = job("loudness", &d.path().join("out"), json!({"file": src}));
    assert!(r["error"].is_null(), "{r}");
}

#[test]
fn loudness_accepts_mpeg_and_avi() {
    let d = tempfile::tempdir().unwrap();
    let mut errors = Vec::new();
    for (name, codec) in [("a.mpg", ["-c:v", "mpeg2video", "-c:a", "mp2"]), ("a.avi", ["-c:v", "libx264", "-c:a", "mp3"])] {
        let src = d.path().join(name);
        movie(&src, &codec);
        let r = job("loudness", &d.path().join(format!("{name}-out")), json!({"file": src}));
        if !r["error"].is_null() { errors.push((name, r)) }
    }
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn loudness_accepts_sound_with_an_estimated_length() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("vbr.aac");
    ffmpeg(&["-f", "lavfi", "-i", "aevalsrc='if(lt(t,20),0.0005,0.4)*sin(2*PI*330*t)+if(lt(t,20),0,0.2)*random(0)':d=60:s=48000", "-q:a", "1.5"], &src);
    let r = job("loudness", &d.path().join("out"), json!({"file": src}));
    assert!(r["error"].is_null(), "{r}");
}

#[test]
fn loudness_accepts_a_video_whose_other_track_is_longer() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("two.mkv");
    ffmpeg(&["-f", "lavfi", "-i", PICTURE, "-f", "lavfi", "-i", TONE, "-f", "lavfi", "-i", "sine=d=14", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-c:a", "aac"], &src);
    let r = job("loudness", &d.path().join("out"), json!({"file": src}));
    assert!(r["error"].is_null(), "{r}");
}

#[test]
fn a_short_loud_sound_is_not_called_silent() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("hit.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=f=440:d=0.35,volume=4"], &src);
    let r = job("loudness", &d.path().join("out"), json!({"file": src}));
    assert!(!r["error"].as_str().unwrap_or("").contains("silent"), "{r}");
}

#[test]
fn a_file_that_is_cut_short_is_refused_but_a_guessed_length_is_not() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n);
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=d=12:a=0.2:c=pink"], &p("half.mp3"));
    let bytes = fs::read(p("half.mp3")).unwrap();
    fs::write(p("half.mp3"), &bytes[..bytes.len() / 2]).unwrap();
    ffmpeg(&["-f", "lavfi", "-i", "anoisesrc=d=20:a=0.2:c=pink", "-q:a", "2", "-write_xing", "0"], &p("plain.mp3"));
    let half = job("loudness", &p("a"), json!({"file": p("half.mp3")}));
    assert!(half["error"].as_str().unwrap().contains("cut short"), "{half}");
    let plain = job("loudness", &p("b"), json!({"file": p("plain.mp3")}));
    assert!(plain["error"].is_null(), "{plain}");
    // A refused job leaves nothing behind.
    assert_eq!(fs::read_dir(p("a")).unwrap().count(), 0);
}

#[cfg(windows)]
mod processes {
    use std::{io, time::Duration};

    #[repr(C)]
    struct Entry { size: u32, usage: u32, id: u32, heap: usize, module: u32, threads: u32, parent: u32, priority: i32, flags: u32, name: [u16; 260] }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(what: u32, process: u32) -> isize;
        fn Process32FirstW(list: isize, entry: *mut Entry) -> i32;
        fn Process32NextW(list: isize, entry: *mut Entry) -> i32;
        fn OpenProcess(access: u32, inherit: i32, id: u32) -> isize;
        fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
        fn GetProcessTimes(handle: isize, start: *mut u64, end: *mut u64, system: *mut u64, own: *mut u64) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    /// An open process. Its number cannot be used again while this is held.
    pub struct Process(isize);
    impl Process {
        /// Processor time used so far.
        pub fn worked(&self) -> Duration {
            let mut t = [0u64; 4];
            let ok = unsafe { GetProcessTimes(self.0, &mut t[0], &mut t[1], &mut t[2], &mut t[3]) };
            assert_ne!(ok, 0, "cannot time the process: {}", io::Error::last_os_error());
            Duration::from_nanos((t[2] + t[3]) * 100)
        }
        pub fn ends_within(&self, time: Duration) -> bool {
            match unsafe { WaitForSingleObject(self.0, time.as_millis() as u32) } {
                0 => true,
                0x102 => false,
                _ => panic!("cannot wait for the process: {}", io::Error::last_os_error()),
            }
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The process with this program name that `parent` started, if it is there now.
    pub fn child(parent: u32, program: &str) -> Option<Process> {
        unsafe {
            let list = CreateToolhelp32Snapshot(2, 0);
            assert_ne!(list, -1, "cannot list processes: {}", io::Error::last_os_error());
            let mut entry: Entry = std::mem::zeroed();
            entry.size = size_of::<Entry>() as u32;
            let (mut more, mut found) = (Process32FirstW(list, &mut entry), None);
            while more != 0 && found.is_none() {
                let end = entry.name.iter().position(|c| *c == 0).unwrap_or(260);
                if entry.parent == parent && String::from_utf16_lossy(&entry.name[..end]).eq_ignore_ascii_case(program) {
                    found = Some(entry.id);
                }
                more = Process32NextW(list, &mut entry);
            }
            CloseHandle(list);
            // Only the rights to wait for it and to time it.
            found.map(|id| OpenProcess(0x0010_1000, 0, id)).filter(|h| *h != 0).map(Process)
        }
    }
}

#[cfg(windows)]
#[test]
fn stopping_a_job_stops_its_ffmpeg() {
    use std::time::{Duration, Instant};
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("long.wav");
    ffmpeg(&["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=3600"], &src);
    let mut child = start("loudness", &d.path().join("out"), &json!({"file": src}));
    let begin = Instant::now();
    let engine = loop {
        if let Some(found) = processes::child(child.id(), "ffmpeg.exe") { break found }
        assert!(child.try_wait().unwrap().is_none(), "the job ended before FFmpeg was seen");
        assert!(begin.elapsed() < Duration::from_secs(120), "FFmpeg never started");
        std::thread::sleep(Duration::from_millis(5));
    };
    // A process stopped while it is still starting takes its unborn child along, which proves nothing.
    while engine.worked() < Duration::from_millis(400) {
        assert!(begin.elapsed() < Duration::from_secs(120), "FFmpeg never got to work");
        assert!(!engine.ends_within(Duration::from_millis(5)), "FFmpeg ended too early for this test");
    }
    child.kill().unwrap();
    child.wait().unwrap();
    // Reading the whole hour takes much longer than this, so FFmpeg has to be stopped, not just finish.
    assert!(engine.ends_within(Duration::from_secs(3)), "FFmpeg is still running");
}

#[cfg(windows)]
#[test]
fn a_source_another_program_holds_is_named_in_plain_words() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("take 1.wav");
    ffmpeg(&["-f", "lavfi", "-i", TONE], &src);
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&src).unwrap();
    let r = job("loudness", &d.path().join("a"), json!({"file": src}));
    assert_eq!(r["error"], "Another program is using take 1.wav. Close it there, then try again.");
    // The same when it is taken after the first look.
    assert_eq!(media_tools::loudness::measure(&src, 0, false).err().unwrap(), r["error"]);
    let qc = job("qc", &d.path().join("q"), json!({"file": src}));
    assert_eq!(qc["files"][0]["flags"][0]["detail"], r["error"]);
    assert!(qc["original_preserved"].is_null(), "nothing was checked: {qc}");
    drop(held);
    let r = job("loudness", &d.path().join("b"), json!({"file": src}));
    assert_eq!((&r["error"], &r["original_preserved"]), (&json!(null), &json!(true)), "{r}");
}

/// FFmpeg measures up to the locked part and reports success.
#[cfg(windows)]
#[test]
fn a_sound_file_with_a_part_locked_is_not_measured_as_a_shorter_one() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("take.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=440:d=20:r=48000"], &src);
    let size = fs::metadata(&src).unwrap().len();
    for (i, at) in [0, size * 3 / 10, size - 9].into_iter().enumerate() {
        let _held = lock(&src, at);
        let r = job("loudness", &d.path().join(i.to_string()), json!({"file": src}));
        assert_eq!(r["error"], "Another program is using take.wav. Close it there, then try again.", "byte {at}: {r}");
    }
}
