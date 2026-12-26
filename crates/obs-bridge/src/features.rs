//! Phase 3 contracts shared by MCP, IPC and the native host.
use crate::*;
use schemars::{schema_for, JsonSchema};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Deserialize, JsonSchema, Default)]
#[serde(transparent)]
pub struct StreamKey(String);
impl StreamKey {
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for StreamKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}
impl std::fmt::Display for StreamKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}
impl Serialize for StreamKey {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str("***")
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StreamProtocol {
    Rtmp,
    Whip,
    Srt,
}
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamConfig {
    pub service: String,
    pub protocol: StreamProtocol,
    pub server_url: String,
    pub stream_key: StreamKey,
}

impl Serialize for StreamConfig {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        redact(json!({"service":self.service,"protocol":self.protocol,"server_url":self.server_url,"stream_key":self.stream_key.expose()})).serialize(s)
    }
}
impl std::fmt::Debug for StreamConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_value(self).map_err(|_| std::fmt::Error)?
        )
    }
}
impl std::fmt::Display for StreamConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

fn object() -> Value {
    json!({})
}
fn resolution() -> String {
    "1920x1080".into()
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DroidCamConfig {
    pub wifi_ip: Option<String>,
    pub wifi_port: Option<u16>,
    pub usb_device: Option<String>,
    pub resolution: String,
    pub video_format: Option<Value>,
    pub enable_audio: bool,
    pub activated: bool,
    pub allow_hw_accel: bool,
    pub deactivate_wns: bool,
    pub sync_av: bool,
    pub extra_settings: Value,
}
impl Default for DroidCamConfig {
    fn default() -> Self {
        Self {
            wifi_ip: None,
            wifi_port: None,
            usb_device: None,
            resolution: resolution(),
            video_format: None,
            enable_audio: false,
            activated: true,
            allow_hw_accel: true,
            deactivate_wns: false,
            sync_av: true,
            extra_settings: object(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Monitoring {
    None,
    MonitorOnly,
    MonitorAndOutput,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SceneItemState {
    pub visible: Option<bool>,
    pub locked: Option<bool>,
    pub order_position: Option<i32>,
    pub alignment: Option<u32>,
    pub crop: Option<Crop>,
    pub bounds: Option<[f32; 2]>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AudioMixerPatch {
    pub gain_db: Option<f32>,
    pub muted: Option<bool>,
    pub mono: Option<bool>,
    pub sync_offset_ms: Option<i64>,
    pub monitoring: Option<Monitoring>,
    pub monitoring_device: Option<String>,
    pub tracks: Option<Vec<u8>>,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VideoConfig {
    pub base_width: u32,
    pub base_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub color_format: String,
    pub color_space: String,
    pub color_range: String,
}
impl Default for VideoConfig {
    fn default() -> Self {
        Self {
            base_width: 1920,
            base_height: 1080,
            output_width: 1920,
            output_height: 1080,
            fps_num: 30,
            fps_den: 1,
            color_format: "NV12".into(),
            color_space: "709".into(),
            color_range: "partial".into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EncoderConfig {
    pub encoder_id: String,
    pub rate_control: String,
    pub bitrate_kbps: u32,
    #[serde(default = "default_keyframe_seconds")]
    pub keyframe_seconds: u32,
    pub cqp: u8,
    pub preset: String,
    pub container: String,
    pub auto_remux: bool,
}
impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            encoder_id: "obs_x264".into(),
            rate_control: "CBR".into(),
            bitrate_kbps: 12000,
            keyframe_seconds: 2,
            cqp: 20,
            preset: "veryfast".into(),
            container: "hybrid_mp4".into(),
            auto_remux: false,
        }
    }
}
fn default_keyframe_seconds() -> u32 {
    2
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterAction {
    Add,
    Update,
    Toggle,
    Remove,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransitionConfig {
    pub kind: String,
    pub duration_ms: u32,
    #[serde(default = "object")]
    pub settings: Value,
}
impl Default for TransitionConfig {
    fn default() -> Self {
        Self {
            kind: "fade_transition".into(),
            duration_ms: 300,
            settings: object(),
        }
    }
}
/// OBS counters may be non-finite while a device or output is starting.
pub(crate) fn finite_stat(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}
fn deserialize_stat<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<f64, D::Error> {
    Ok(finite_stat(
        Option::<f64>::deserialize(deserializer)?.unwrap_or_default(),
    ))
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ObsStats {
    #[serde(default, deserialize_with = "deserialize_stat")]
    pub fps: f64,
    pub dropped_frames: u64,
    pub skipped_frames: u64,
    #[serde(default, deserialize_with = "deserialize_stat")]
    pub cpu_percent: f64,
    #[serde(default, deserialize_with = "deserialize_stat")]
    pub memory_mb: f64,
    pub active_outputs: Vec<String>,
    #[serde(default)]
    pub outputs: Value,
}

/// Variant schemas are the single source of truth for all public command surfaces.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum FeatureRequest {
    ListPlugins {},
    ListCapabilities {},
    ImportSceneCollection {
        json_or_path: Value,
    },
    ConfigureDroidcam {
        scene: String,
        name: String,
        config: DroidCamConfig,
    },
    ListTransitions {},
    SetTransition {
        kind: String,
        duration_ms: u32,
        #[serde(default = "object")]
        settings: Value,
    },
    SetStudioMode {
        enabled: bool,
    },
    SetPreviewScene {
        name: String,
    },
    TransitionToProgram {},
    ConfigureStream {
        config: StreamConfig,
    },
    StartStream {},
    StopStream {},
    StartVirtualCam {},
    StopVirtualCam {},
    ConfigureReplayBuffer {
        max_seconds: u32,
        max_mb: u32,
    },
    StartReplayBuffer {},
    SaveReplay {
        output_dir: Option<PathBuf>,
    },
    StopReplayBuffer {},
    ListProfiles {},
    SetProfile {
        name: String,
    },
    ConfigureVideo {
        #[serde(flatten)]
        config: VideoConfig,
    },
    ConfigureEncoder {
        #[serde(flatten)]
        config: EncoderConfig,
    },
    UpdateSourceSettings {
        scene: String,
        source: String,
        settings_patch: Value,
        #[serde(default)]
        refresh_browser: bool,
    },
    SetSceneItemState {
        scene: String,
        source: String,
        #[serde(flatten)]
        state: SceneItemState,
    },
    CreateGroup {
        scene: String,
        group_name: String,
        item_names: Vec<String>,
    },
    ManageFilter {
        scene: String,
        source: String,
        action: FilterAction,
        name: String,
        kind: Option<String>,
        enabled: Option<bool>,
        settings: Option<Value>,
    },
    SetAudioMixer {
        source: String,
        #[serde(flatten)]
        patch: AudioMixerPatch,
    },
    ListHotkeys {},
    SetHotkey {
        action: String,
        keys: Vec<String>,
    },
    TriggerHotkey {
        action: String,
    },
    GetStats {},
}
pub fn feature_tools() -> Vec<Value> {
    let root = serde_json::to_value(schema_for!(FeatureRequest)).unwrap();
    root["oneOf"].as_array().unwrap().iter().map(|variant| {
        let mut schema=variant.clone();
        let op=schema["properties"]["op"]["const"].as_str().unwrap().to_owned();
        schema["properties"].as_object_mut().unwrap().remove("op");
        schema["required"].as_array_mut().unwrap().retain(|v|v!="op");
        schema["$defs"]=root["$defs"].clone();
        schema["additionalProperties"]=json!(false);
        feature_schema_constraints(&mut schema,&op);
        json!({"name":format!("obs_{op}"),"description":format!("Studio {}. Native execution requires an available capability; mock mode is simulated.",op.replace('_'," ")),"inputSchema":schema})
    }).collect()
}
pub fn decode_feature(name: &str, mut args: Value) -> Result<FeatureRequest> {
    let op = name
        .strip_prefix("obs_")
        .ok_or_else(|| Error::Invalid("Unknown studio tool".into()))?;
    validate_settings(&args)?;
    args["op"] = json!(op);
    // Do not echo attacker-controlled argument values (especially credentials) in parse errors.
    serde_json::from_value(args)
        .map_err(|_| Error::Invalid(format!("Invalid arguments for obs_{op}")))
}
pub fn redact(value: Value) -> Value {
    fn sensitive(key: &str) -> bool {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "stream_key"
                | "streamkey"
                | "api_key"
                | "apikey"
                | "password"
                | "bearer_token"
                | "access_token"
                | "refresh_token"
                | "id_token"
                | "authorization"
                | "client_secret"
        )
    }
    fn collect(value: &Value, secrets: &mut Vec<String>) {
        match value {
            Value::Object(o) => {
                for (k, v) in o {
                    if sensitive(k) {
                        if let Some(v) = v.as_str().filter(|v| !v.is_empty() && *v != "***") {
                            secrets.push(v.into());
                        }
                    } else {
                        collect(v, secrets);
                    }
                }
            }
            Value::Array(a) => {
                for v in a {
                    collect(v, secrets);
                }
            }
            _ => {}
        }
    }
    fn scrub(value: Value, secrets: &[String]) -> Value {
        match value {
            Value::Object(o) => Value::Object(
                o.into_iter()
                    .map(|(k, v)| {
                        let v = if sensitive(&k) {
                            json!("***")
                        } else {
                            scrub(v, secrets)
                        };
                        (k, v)
                    })
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.into_iter().map(|v| scrub(v, secrets)).collect()),
            Value::String(mut s) => {
                for secret in secrets {
                    s = s.replace(secret, "***");
                }
                json!(s)
            }
            v => v,
        }
    }
    let mut secrets = vec![];
    collect(&value, &mut secrets);
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    scrub(value, &secrets)
}
fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["token", "key", "secret", "pass", "auth", "sig", "session", "code"]
        .iter()
        .any(|part| name.contains(part))
}
/// Hide the parts of an address that work like a password: the sign-in before
/// the host, named query values, and the stream key at the end of an RTMP path.
fn mask_address(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.into();
    };
    let cut = rest.find(['?', '#']).unwrap_or(rest.len());
    let (place, query) = rest.split_at(cut);
    let (host, path) = place.split_at(place.find('/').unwrap_or(place.len()));
    let host = host
        .rsplit_once('@')
        .map_or(host.to_owned(), |(_, host)| format!("***@{host}"));
    let mut path = path.to_owned();
    if scheme.to_ascii_lowercase().ends_with("rtmp") || scheme.to_ascii_lowercase().ends_with("rtmps") {
        if let Some(last) = path.rfind('/').filter(|n| *n > 0 && n + 1 < path.len()) {
            path.replace_range(last + 1.., "***");
        }
    }
    let mut out = format!("{scheme}://{host}{path}");
    for part in query.split_inclusive(['?', '#', '&']) {
        let end = part.trim_end_matches(['?', '#', '&']);
        match end.split_once('=') {
            Some((name, value)) if secret_name(name) && !value.is_empty() => {
                out += &format!("{name}=***{}", &part[end.len()..]);
            }
            _ => out += part,
        }
    }
    out
}
/// Home networks use the same few addresses everywhere, so those say nothing.
/// Any other internet address can lead to a person.
fn hide_internet_addresses(text: &str) -> String {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let four = |a: Ipv4Addr| !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast());
    let six = |a: Ipv6Addr| {
        a.to_ipv4_mapped().map_or(
            !(a.is_loopback() || a.is_unspecified() || a.segments()[0] & 0xffc0 == 0xfe80 || a.segments()[0] & 0xfe00 == 0xfc00),
            four,
        )
    };
    let part = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(from) = rest.find(part) {
        let run = &rest[from..];
        let run = &run[..run.find(|c| !part(c)).unwrap_or(run.len())];
        out += &rest[..from];
        rest = &rest[from + run.len()..];
        // The end of a sentence or a label is not a part of the address.
        let mut word = run.trim_end_matches('.');
        if word.ends_with(':') && !word.ends_with("::") {
            word = &word[..word.len() - 1];
        }
        let lead = usize::from(word.starts_with(':') && !word.starts_with("::"));
        if word[lead..].parse().is_ok_and(six) {
            out += &run[..lead];
            out += "***";
            out += &run[word.len()..];
            continue;
        }
        let mut last = out.chars().last().unwrap_or(' ');
        for piece in run.split_inclusive(|c: char| c != '.' && !c.is_ascii_digit()) {
            let number = piece.trim_end_matches(|c: char| !c.is_ascii_digit());
            // "v1.2.3.4" is a version.
            if !last.is_alphanumeric() && number.parse().is_ok_and(four) {
                out += "***";
                out += &piece[number.len()..];
            } else {
                out += piece;
            }
            last = piece.chars().last().unwrap_or(' ');
        }
    }
    out + rest
}
/// For free text such as an error message.
pub fn redact_text(text: &str) -> String {
    let edge = |c: char| c.is_whitespace() || "\"'`<>()[]{},;".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut bearer = false;
    for piece in text.split_inclusive(edge) {
        let word = piece.trim_end_matches(edge);
        let tail = &piece[word.len()..];
        if word.contains("://") {
            out += &mask_address(word);
        } else if bearer && !word.is_empty() {
            out += "***";
        } else {
            match word.split_once(['=', ':']) {
                Some((name, value)) if value.len() >= 8 && secret_name(name) => {
                    out += &word[..=name.len()];
                    out += "***";
                }
                _ => out += word,
            }
        }
        if !word.is_empty() {
            bearer = word.trim_end_matches(':').eq_ignore_ascii_case("bearer");
        }
        out += tail;
    }
    hide_internet_addresses(&out)
}
/// Stricter than `redact`, for anything that leaves this computer. The
/// person's own forms still need the full address, so they use `redact`.
pub fn redact_outgoing(value: Value) -> Value {
    fn walk(key: &str, value: Value) -> Value {
        match value {
            Value::Object(o) => Value::Object(
                o.into_iter()
                    .map(|(k, v)| {
                        let v = walk(&k, v);
                        (k, v)
                    })
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.into_iter().map(|v| walk(key, v)).collect()),
            Value::String(s) => {
                // "key" and "token" also name lights and keyframes. A
                // credential is one long word.
                let named = matches!(key.to_ascii_lowercase().as_str(), "token" | "key" | "secret");
                if named && s.len() >= 16 && !s.contains(char::is_whitespace) {
                    json!("***")
                } else {
                    json!(redact_text(&s))
                }
            }
            v => v,
        }
    }
    walk("", redact(value))
}
#[cfg(test)]
mod redaction_tests {
    use super::*;
    #[test]
    fn addresses_and_errors_keep_their_meaning_but_not_their_secrets() {
        for (from, to) in [
            ("https://user:pw@host/overlay?theme=dark&access_token=abc123&size=2", "https://***@host/overlay?theme=dark&access_token=***&size=2"),
            ("https://host/a#token=abc", "https://host/a#token=***"),
            ("rtmps://live.example/app/sk_live_1", "rtmps://live.example/app/***"),
            ("rtmps://live.example/app", "rtmps://live.example/app"),
            ("Could not open (rtmp://h/app/k3y), try again.", "Could not open (rtmp://h/app/***), try again."),
            ("Authorization: Bearer eyJhbGci.x", "Authorization: Bearer ***"),
            ("stream_key=abcdefgh12 failed", "stream_key=*** failed"),
            ("Scene: Keyboard cam. Key: C", "Scene: Keyboard cam. Key: C"),
            ("Pressed ctrl+k at 10:42", "Pressed ctrl+k at 10:42"),
            ("No answer from 203.0.113.5:1935.", "No answer from ***:1935."),
            ("peer=203.0.113.5, [2001:db8::7]:443", "peer=***, [***]:443"),
            ("rtmp://203.0.113.5/live/k3y", "rtmp://***/live/***"),
            ("ends with 2001:db8::7: refused, ::ffff:203.0.113.5", "ends with ***: refused, ***"),
            ("Phone at http://192.168.1.20:4747/video, here 127.0.0.1 and ::1", "Phone at http://192.168.1.20:4747/video, here 127.0.0.1 and ::1"),
            ("Version 33.0.3, driver 32.0.15.7283, v1.2.3.4", "Version 33.0.3, driver 32.0.15.7283, v1.2.3.4"),
            ("Clip 01:02:03:04, card aa:bb:cc:dd:ee:ff, a::, 5.", "Clip 01:02:03:04, card aa:bb:cc:dd:ee:ff, ***, 5."),
        ] {
            assert_eq!(redact_text(from), to);
        }
    }
    #[test]
    fn outgoing_context_hides_credentials_and_keeps_named_objects() {
        let v = redact_outgoing(json!({"layers":[{"url":"https://h/w?key=s3cret","key":"front"}],
            "token":"0123456789abcdef0123","light":{"key":{"power":2}},"api_key":"short","note":"see 0123"}));
        assert_eq!(v["layers"][0], json!({"url":"https://h/w?key=***","key":"front"}));
        assert_eq!(v["token"], "***");
        assert_eq!(v["api_key"], "***");
        assert_eq!(v["light"]["key"]["power"], 2);
        assert_eq!(v["note"], "see 0123");
    }
}
#[derive(Default)]
pub(crate) struct FeatureState {
    pub detached_sources: BTreeMap<String, SourceInfo>,
    pub encoder_configured: bool,
    pub video_configured: bool,
    pub collection: Option<Value>,
    pub studio_mode: bool,
    pub preview: Option<String>,
    pub transition: TransitionConfig,
    pub stream: Option<StreamConfig>,
    pub streaming: bool,
    pub virtual_cam: bool,
    pub replay: Option<(u32, u32)>,
    pub replay_active: bool,
    pub profiles: BTreeMap<String, Value>,
    pub profile: Option<String>,
    pub video: VideoConfig,
    pub encoder: EncoderConfig,
    pub hotkeys: BTreeMap<String, Vec<String>>,
    pub item_state: BTreeMap<String, SceneItemState>,
    pub audio_state: BTreeMap<String, AudioMixerPatch>,
    pub filter_enabled: BTreeMap<String, bool>,
}
pub const SOURCES: &[&str] = &[
    "droidcam_obs",
    "dshow_input",
    "wasapi_input_capture",
    "wasapi_output_capture",
    "browser_source",
    "monitor_capture",
    "window_capture",
    "game_capture",
    "ffmpeg_source",
    "vlc_source",
    "image_source",
    "text_gdiplus",
    "color_source",
    "group",
    "scene",
];
pub const FILTERS: &[&str] = &[
    "noise_suppress_filter_v2",
    "compressor_filter",
    "limiter_filter",
    "expander_filter",
    "gain_filter",
    "eq_filter",
    "vst_filter",
    "chroma_key_filter_v2",
    "color_filter_v2",
    "clut_filter",
    "sharpness_filter_v2",
];
pub const TRANSITIONS: &[&str] = &[
    "cut_transition",
    "fade_transition",
    "swipe_transition",
    "slide_transition",
    "obs_stinger_transition",
    "luma_wipe_transition",
];
pub const ENCODERS: &[&str] = &[
    "jim_nvenc",
    "amd_amf_h264",
    "amd_amf_hevc",
    "obs_x264",
    "ffmpeg_aac",
];

fn feature_schema_constraints(schema: &mut Value, op: &str) {
    let props = schema["properties"].as_object_mut().unwrap();
    for key in ["settings", "settings_patch"] {
        if let Some(p) = props.get_mut(key) {
            *p = if key == "settings" && op == "manage_filter" {
                json!({"anyOf":[{"type":"object","additionalProperties":true},{"type":"null"}]})
            } else {
                json!({"type":"object","additionalProperties":true})
            };
        }
    }
    if let Some(p) = props.get_mut("json_or_path") {
        *p = json!({"anyOf":[{"type":"string","minLength":1},{"type":"object","required":["sources"],"properties":{"sources":{"type":"array"}}}]});
    }
    for (key, min, max) in [
        ("duration_ms", 0, 60000),
        ("max_seconds", 1, 3600),
        ("max_mb", 1, 65536),
        ("bitrate_kbps", 50, 1_000_000),
        ("cqp", 0, 51),
        ("fps_num", 1, u32::MAX as u64),
        ("fps_den", 1, u32::MAX as u64),
    ] {
        if let Some(p) = props.get_mut(key) {
            p["minimum"] = json!(min);
            p["maximum"] = json!(max);
        }
    }
    for key in ["base_width", "base_height", "output_width", "output_height"] {
        if let Some(p) = props.get_mut(key) {
            p["minimum"] = json!(16);
            p["maximum"] = json!(8192);
            p["multipleOf"] = json!(2);
        }
    }
    for (key, values) in [
        ("encoder_id", json!(&ENCODERS[..4])),
        ("rate_control", json!(["CQP", "CBR", "VBR"])),
        ("container", json!(["mkv", "mp4", "hybrid_mp4", "mov"])),
        (
            "color_format",
            json!(["NV12", "I420", "I444", "P010", "BGRA"]),
        ),
        (
            "color_space",
            json!(["601", "709", "srgb", "2100_pq", "2100_hlg"]),
        ),
        ("color_range", json!(["partial", "full"])),
    ] {
        if let Some(p) = props.get_mut(key) {
            p["enum"] = values;
        }
    }
    if op == "set_transition" {
        props.get_mut("kind").unwrap()["enum"] = json!(TRANSITIONS);
    }
    if let Some(p) = props.get_mut("tracks") {
        *p = json!({"anyOf":[{"type":"array","maxItems":6,"uniqueItems":true,"items":{"type":"integer","minimum":1,"maximum":6}},{"type":"null"}]});
    }
    let defs = &mut schema["$defs"];
    if let Some(config) = defs.get_mut("DroidCamConfig") {
        config["properties"]["extra_settings"] =
            json!({"type":"object","additionalProperties":true,"default":{}});
        config["properties"]["video_format"] = json!({"anyOf":[{"type":"integer","minimum":0,"maximum":2},{"type":"string","enum":["AVC","H264","H.264","MJPEG","MJPG","HEVC","H265","H.265"]},{"type":"null"}]});
    }
    if let Some(config) = defs.get_mut("StreamConfig") {
        config["properties"]["stream_key"] =
            json!({"type":"string","minLength":1,"writeOnly":true});
    }
}

#[cfg(test)]
mod stats_tests {
    use super::*;
    #[test]
    fn non_finite_native_stats_are_zero_before_json() {
        for input in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let value = finite_stat(input);
            assert_eq!(value, 0.0);
            assert_eq!(serde_json::to_value(value).unwrap(), json!(0.0));
        }
        assert_eq!(finite_stat(29.97), 29.97);
    }
    #[test]
    fn stats_accept_legacy_null_numbers_and_preserve_finite_numbers() {
        for fields in [
            json!({"fps":null,"cpu_percent":null,"memory_mb":null}),
            json!({"fps":29.97,"cpu_percent":12.5,"memory_mb":256.0}),
        ] {
            let mut raw = fields.clone();
            raw["dropped_frames"] = json!(0);
            raw["skipped_frames"] = json!(0);
            raw["active_outputs"] = json!([]);
            let stats: ObsStats = serde_json::from_value(raw).unwrap();
            assert_eq!(stats.fps, fields["fps"].as_f64().unwrap_or_default());
            assert_eq!(
                stats.cpu_percent,
                fields["cpu_percent"].as_f64().unwrap_or_default()
            );
            assert_eq!(
                stats.memory_mb,
                fields["memory_mb"].as_f64().unwrap_or_default()
            );
            assert!(!serde_json::to_value(stats).unwrap()["fps"].is_null());
        }
    }
}
