//! Speech engines. Anything that implements `Engine` can do the listening. The built-in one
//! runs a helper program that answers JSON lines; `helper.py` documents them.
use crate::Word;
use media_core::{local_path, number, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{channel, Receiver},
    time::Duration,
};

const HELPER: &str = include_str!("helper.py");
const NOT_INSTALLED: &str =
    "No speech engine is installed. Install faster-whisper for Python, or set LOGICCUT_PYTHON to the Python that has it.";

#[derive(Debug, Deserialize)]
pub struct Phrase {
    pub words: Vec<Word>,
    /// From a second try at sound the engine first passed over, so more often invented.
    #[serde(default)]
    pub again: bool,
}

/// What was heard in one part, timed from the start of that part.
#[derive(Debug, Deserialize)]
pub struct Heard {
    pub language: Option<String>,
    pub segments: Vec<Phrase>,
    /// The pieces of sound the engine was given, if it was given them without the pauses between.
    #[serde(default)]
    pub stretches: Vec<[f64; 2]>,
    /// Places that sound like speech, whether or not words came out.
    #[serde(default)]
    pub voices: Vec<[f64; 2]>,
}

pub trait Engine {
    fn name(&self) -> &str;
    /// `audio` is a 16 kHz mono WAV file.
    fn hear(&mut self, audio: &Path, language: Option<&str>) -> Result<Heard>;
}

/// Everything that decides which words come out, except the recording itself.
pub struct Choice {
    /// A program that speaks the helper's protocol, instead of Python and faster-whisper.
    program: Option<PathBuf>,
    python: PathBuf,
    pub model: Option<PathBuf>,
    pub device: String,
    threads: u32,
}

impl Choice {
    /// Programs come only from the environment, so a job's settings can never start one.
    pub fn new(config: &Value) -> Result<Self> {
        let program = env::var_os("LOGICCUT_SPEECH_ENGINE").map(PathBuf::from);
        if program.as_ref().is_some_and(|p| !p.is_file()) {
            return Err("The speech engine set in LOGICCUT_SPEECH_ENGINE was not found".into());
        }
        let device = match config["device"].as_str() {
            Some(d @ ("cpu" | "cuda")) => d,
            None if config["device"].is_null() => "cpu",
            _ => return Err("device must be cpu or cuda".into()),
        };
        Ok(Self {
            model: if program.is_some() { None } else { Some(find_model(&config["model"])?) },
            program,
            python: env::var_os("LOGICCUT_PYTHON").unwrap_or_else(|| "python".into()).into(),
            device: device.into(),
            threads: number(config, "threads", 4., 1., 64.)? as u32,
        })
    }

    pub fn identity(&self) -> Value {
        json!({ "program": self.program, "model": self.model, "device": self.device })
    }

    pub fn start(&self, log: &Path) -> Result<Helper> {
        let mut c = match &self.program {
            Some(program) => Command::new(program),
            None => {
                let mut c = Command::new(&self.python);
                c.args(["-B", "-X", "utf8", "-c", HELPER]);
                c
            }
        };
        c.env("HF_HUB_OFFLINE", "1").env("TRANSFORMERS_OFFLINE", "1").env("HF_HUB_DISABLE_TELEMETRY", "1");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_4000); // no window, below normal priority
        let log_file = std::fs::File::create(log).map_err(|e| format!("Cannot write in the job folder: {e}"))?;
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(log_file);
        let mut child = c.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => NOT_INSTALLED.to_string(),
            _ => format!("The speech engine cannot start: {e}"),
        })?;
        let (send, answers) = channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || out.lines().map_while(|l| l.ok()).try_for_each(|l| send.send(l)));
        let mut helper = Helper { requests: child.stdin.take(), child, answers, name: String::new() };
        let setup = json!({ "model": self.model, "device": self.device, "threads": self.threads });
        let hello = helper.ask(&setup, 300).map_err(|e| if e == STOPPED { helper.silence(log) } else { e })?;
        helper.name = hello["ready"].as_str().ok_or("The speech engine gave an unexpected answer")?.into();
        Ok(helper)
    }
}

const STOPPED: &str = "The speech engine stopped. Finished parts are kept. Run this job again to continue.";

pub struct Helper {
    child: Child,
    requests: Option<ChildStdin>,
    answers: Receiver<String>,
    name: String,
}

impl Helper {
    /// Why an engine said nothing at all when it was started.
    fn silence(&mut self, log: &Path) -> String {
        // A program closes its output a moment before it ends.
        let mut ended = || matches!(self.child.try_wait(), Ok(Some(_)));
        if !(0..50).any(|_| ended() || { std::thread::sleep(Duration::from_millis(100)); false }) {
            return "The speech engine took too long to start. Close other programs and run this job again.".into();
        }
        let said = std::fs::read(log).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
        // A stand-in such as the Windows Store's Python also ends at once, but without these.
        if said.contains("Fatal Python error") || said.contains("Traceback (most recent call last)") {
            "Python is installed but cannot start, so speech cannot be recognized. Repair Python, or set LOGICCUT_PYTHON to one that works. Details are in engine.log.".into()
        } else {
            NOT_INSTALLED.into()
        }
    }

    fn ask(&mut self, request: &Value, seconds: u64) -> Result<Value> {
        let pipe = self.requests.as_mut().ok_or(STOPPED)?;
        writeln!(pipe, "{request}").and_then(|_| pipe.flush()).map_err(|_| STOPPED)?;
        let line = self.answers.recv_timeout(Duration::from_secs(seconds)).map_err(|_| STOPPED)?;
        let v: Value = serde_json::from_str(&line).map_err(|_| "The speech engine gave an unexpected answer")?;
        match v["error"].as_str() {
            Some(_) if v["missing"] == true => Err(NOT_INSTALLED.into()),
            Some(e) => Err(e.into()),
            None => Ok(v),
        }
    }
}

impl Engine for Helper {
    fn name(&self) -> &str {
        &self.name
    }
    fn hear(&mut self, audio: &Path, language: Option<&str>) -> Result<Heard> {
        let answer = self.ask(&json!({ "audio": audio, "language": language }), 3600)?;
        serde_json::from_value(answer).map_err(|_| "The speech engine gave an unexpected answer".into())
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.requests = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn is_model(folder: &Path) -> bool {
    ["model.bin", "config.json", "tokenizer.json"].iter().all(|f| folder.join(f).is_file())
}

/// A folder, or a name such as "small" looked up beside Studio and in the Hugging Face cache.
fn find_model(setting: &Value) -> Result<PathBuf> {
    let wanted = match setting {
        Value::Null => env::var("LOGICCUT_SPEECH_MODEL").ok(),
        Value::String(s) => Some(s.clone()),
        _ => return Err("model must be a name or a folder".into()),
    };
    if let Some(w) = wanted.as_deref().filter(|w| w.contains(['/', '\\'])) {
        let folder = local_path(&json!(w))?;
        return if is_model(&folder) { Ok(folder) } else { Err("That folder does not hold a complete speech model".into()) };
    }
    let var = |name: &str| env::var_os(name).map(PathBuf::from);
    let beside = env::current_exe().ok().and_then(|p| Some(p.parent()?.join("models")));
    let cache = var("HF_HUB_CACHE")
        .or_else(|| Some(var("HF_HOME")?.join("hub")))
        .or_else(|| Some(var("USERPROFILE").or_else(|| var("HOME"))?.join(".cache/huggingface/hub")));
    let list = |folder: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect()
    };
    let cached = cache.map(|c| list(&c)).unwrap_or_default();
    let find = |name: &str| {
        let ending = format!("--faster-whisper-{name}");
        beside.iter().map(|b| b.join(name)).chain(
            cached.iter().filter(|p| p.to_string_lossy().ends_with(&ending)).flat_map(|p| list(&p.join("snapshots"))),
        ).find(|p| is_model(p))
    };
    match wanted {
        Some(name) => find(&name).ok_or_else(|| format!("The speech model \"{name}\" is not installed")),
        None => ["small", "base", "large-v3-turbo", "medium", "large-v3", "tiny", "small.en", "base.en", "tiny.en"]
            .iter().find_map(|n| find(n))
            .ok_or_else(|| "No speech model is installed. Add one, or set LOGICCUT_SPEECH_MODEL to its folder.".into()),
    }
}
