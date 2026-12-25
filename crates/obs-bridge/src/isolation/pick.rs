//! A pick list is a single-use, short-lived comparison against the local
//! project. No selection is armed persistently, even if Record is pressed again.
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};

const MAX_SOURCES: usize = 6;
const MAX_OVERLAYS: usize = 12;
const MAX_CHOICES: usize = 2048;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IsolatedSelection {
    pub token: Uuid,
    pub sources: Vec<String>,
    #[serde(default)]
    pub clean: Option<String>,
    #[serde(default)]
    pub overlays: Vec<String>,
    pub hidden: Vec<String>,
    pub width: u32,
    pub scratch_bus: u8,
}

#[derive(Clone, Copy, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub(super) enum Role {
    Clean,
    Angle,
    Graphic,
}

#[derive(Clone, Debug)]
pub(super) struct Selected {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) role: Role,
    pub(super) key: Option<u64>,
    pub(super) address: usize,
    pub(super) number: u8,
}

#[derive(Debug)]
pub(super) struct Plan {
    pub(super) id: Uuid,
    pub(super) selected: Vec<Selected>,
    pub(super) width: u32,
    pub(super) path: PathBuf,
    pub(super) scratch: u8,
}

#[derive(PartialEq, Eq, Debug)]
struct Choice {
    hash: Option<u64>,
    kind: &'static str,
    approval: Option<&'static str>,
    graphic: bool,
    /// Program shows the whole picture. Cropping it later needs a new review.
    full: bool,
    name: String,
    address: usize,
}
pub(super) struct Catalog {
    born: Instant,
    token: Uuid,
    choices: BTreeMap<String, Choice>,
    scratch: u8,
}

fn fingerprint(settings: &Value) -> u64 {
    // In-memory equality comparison only. Include every acquisition setting,
    // including plugin-specific nested fields and host/device aliases.
    let mut h = DefaultHasher::new();
    settings.to_string().hash(&mut h);
    h.finish()
}

pub(super) fn identity(source: &SourceInfo) -> Option<u64> {
    // A flat color has no device or file to rebind. Its edits are visible in
    // the separate picture, just like adjustable source filters.
    if source.kind == SourceKind::Color {
        None
    } else {
        Some(fingerprint(&source.settings))
    }
}

/// Why an approved input can no longer be recorded. One that is gone was not
/// replaced, and the person should be told which of the two happened.
pub(super) fn departed(scenes: &[SceneInfo], selected: &Selected) -> Option<&'static str> {
    match scenes
        .iter()
        .flat_map(|s| &s.items)
        .find(|i| i.source.id == selected.id)
    {
        None => Some(views::DISCONNECTED),
        Some(i) if identity(&i.source) != selected.key => Some(views::REPLACED),
        Some(_) => None,
    }
}

fn rebound(old: Option<u64>, new: &Value, reconnect: bool) -> bool {
    old.is_some_and(|v| reconnect || fingerprint(new) != v)
}

impl LibObsBackend {
    /// Called while the OBS owner still holds the previous source binding.
    /// Detach private video synchronously before an update can reopen a device,
    /// window or file, even if the plugin fails part-way through the operation.
    pub(in crate::native) fn isolate_before_source_update(
        &self,
        id: &str,
        settings: &Value,
        reconnect: bool,
    ) {
        let mut state = self.isolation.borrow_mut();
        if state
            .catalog
            .as_ref()
            .and_then(|c| c.choices.get(id))
            .is_some_and(|c| rebound(c.hash, settings, reconnect))
        {
            state.catalog = None;
        }
        let Some(session) = state.running.as_mut() else {
            return;
        };
        if let Some(view) = session.views.iter_mut().find(|v| v.selected.id == id) {
            if view.problem.is_none() && rebound(view.selected.key, settings, reconnect) {
                view.lose(views::frame(&self.lib), views::REPLACED);
            }
        }
    }
}

pub(super) fn public_text(s: &str, limit: usize) -> Option<String> {
    let s = s.trim();
    if s.is_empty()
        || s.chars().count() > limit
        || s.chars().any(|c| c.is_control())
        || s.contains(['\\', '/', '@'])
        || s.contains("://")
        || s.split_whitespace().any(|v| v.len() > 48)
    {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if [
        "password",
        "passwd",
        "stream key",
        "stream_key",
        "bearer ",
        "auth=",
        "token=",
        "secret=",
        "api_key",
        "api-key",
        "sk-",
        "rtmp:",
        "live_",
        "usb#",
        "vid_",
        "pid_",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return None;
    }
    Some(s.to_owned())
}

fn classify(source: &SourceInfo) -> Option<(&'static str, bool)> {
    let media = match &source.kind {
        SourceKind::CameraDshow => "Camera",
        SourceKind::DroidCam => "DroidCam",
        SourceKind::DisplayCapture => "Screen",
        SourceKind::WindowCapture => "Window",
        SourceKind::Media => "Video",
        SourceKind::Image => "Image",
        SourceKind::Color => "Color",
        SourceKind::Custom(id) if id == "game_capture" => "Game",
        SourceKind::Custom(id)
            if id == GRAPHIC_ID && layout::graphic(&source.settings).is_some() =>
        {
            return Some(("Graphic", true))
        }
        _ => return None,
    };
    Some((media, false))
}

fn approval(visible: bool, kind: &str, full: bool) -> Option<&'static str> {
    if !visible {
        Some("off_program")
    } else if matches!(kind, "Window" | "Game" | "Screen") {
        Some("desktop")
    } else if !full {
        Some("uncropped")
    } else {
        None
    }
}

fn choices(
    backend: &LibObsBackend,
    scenes: &[SceneInfo],
    program: Option<&str>,
    rate: Rate,
) -> (BTreeMap<String, Choice>, Vec<Value>) {
    let scene = scenes.iter().find(|s| Some(s.id.as_str()) == program);
    let active: BTreeMap<_, _> = scene
        .into_iter()
        .flat_map(|s| &s.items)
        .filter(|i| {
            i.transform.visible
                && backend.items.get(&i.id).is_some_and(|&p| {
                    !p.is_null()
                        && backend
                            .lib
                            .optional
                            .obs_sceneitem_visible
                            .is_some_and(|get| unsafe { get(p) })
                })
        })
        .map(|i| (i.source.id.as_str(), i))
        .collect();
    let mut catalog = BTreeMap::new();
    let mut rows = vec![];
    let mut seen = BTreeSet::new();
    for item in scene
        .into_iter()
        .chain(scenes.iter())
        .flat_map(|s| &s.items)
    {
        if rows.len() >= MAX_CHOICES {
            break;
        }
        let source = &item.source;
        if !seen.insert(source.id.as_str()) {
            continue;
        }
        let Some((label, graphic)) = classify(source) else {
            continue;
        };
        let Some(&raw) = backend.sources.get(&source.id) else {
            continue;
        };
        if raw.is_null()
            || unsafe { (backend.lib.obs_source_get_output_flags)(raw) } & ffi::OBS_SOURCE_VIDEO
                == 0
        {
            continue;
        }
        let enabled = backend
            .lib
            .optional
            .obs_source_enabled
            .is_some_and(|get| unsafe { get(raw) });
        let on = active.get(source.id.as_str());
        let visible = enabled && on.is_some();
        let full = graphic || on.is_some_and(|i| layout::shows_full_picture(backend, i, rate));
        let approval = approval(visible, label, full);
        let name = public_text(&source.name, 80)
            .unwrap_or_else(|| format!("{label} {}", catalog.len() + 1));
        let (width, height) = views::size(&backend.lib, raw);
        rows.push(json!({"id":source.id,"name":name,"kind":label,"graphic":graphic,
            "visible":visible,"approval":approval,"full":full,"enabled":enabled,"width":width,"height":height,"filtered":!source.filters.is_empty()}));
        if enabled {
            catalog.insert(
                source.id.clone(),
                Choice {
                    hash: identity(source),
                    kind: label,
                    name,
                    approval,
                    graphic,
                    full,
                    address: raw as usize,
                },
            );
        }
    }
    (catalog, rows)
}

impl Catalog {
    fn plan(
        self,
        request: IsolatedSelection,
        now: &BTreeMap<String, Choice>,
        config: &RecordingConfig,
    ) -> Result<Plan> {
        let invalid = |m: &str| Error::Invalid(m.into());
        if request.token != self.token || self.born.elapsed() > Duration::from_secs(240) {
            return Err(invalid("Review the feeds again. This selection expired."));
        }
        if request.scratch_bus != self.scratch || config.audio_tracks.first() != Some(&self.scratch)
        {
            return Err(invalid("Audio routing changed. Review your feeds again."));
        }
        if !matches!(request.width, 960 | 1280 | 1920 | 3840)
            || request.sources.len() > MAX_SOURCES
            || request.overlays.len() > MAX_OVERLAYS
            || request.hidden.len() > MAX_SOURCES + 1 + MAX_OVERLAYS
        {
            return Err(invalid("Review the number of sources and recording size."));
        }
        if request.clean.is_none() && request.sources.is_empty() {
            return Err(invalid("Choose at least one separate video feed."));
        }
        let id = config
            .output_path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| Uuid::parse_str(s).ok().filter(|id| id.to_string() == s))
            .ok_or_else(|| invalid("Use a new Studio take for separate feeds."))?;
        let mut selected = Vec::new();
        let mut seen = BTreeSet::new();
        let mut hidden: BTreeSet<_> = request.hidden.iter().cloned().collect();
        if hidden.len() != request.hidden.len() {
            return Err(invalid("Review the hidden feeds."));
        }
        for (id, role) in request
            .clean
            .into_iter()
            .map(|v| (v, Role::Clean))
            .chain(request.sources.into_iter().map(|v| (v, Role::Angle)))
            .chain(request.overlays.into_iter().map(|v| (v, Role::Graphic)))
        {
            let old = self
                .choices
                .get(&id)
                .ok_or_else(|| invalid("A selected source is unavailable."))?;
            if Some(old) != now.get(&id) || old.graphic != (role == Role::Graphic) {
                return Err(invalid(
                    "A source or its visibility changed. Review the feeds again.",
                ));
            }
            if !seen.insert(id.clone()) {
                return Err(invalid("Each source can be selected only once."));
            }
            if old.approval.is_some() && !hidden.remove(&id) {
                return Err(invalid(
                    "Confirm each full or hidden picture before recording.",
                ));
            }
            selected.push(Selected {
                id,
                name: old.name.clone(),
                role,
                key: old.hash,
                address: old.address,
                number: selected.len() as u8 + 1,
            });
        }
        if !hidden.is_empty() {
            return Err(invalid("Review hidden feeds before starting."));
        }
        Ok(Plan {
            id,
            selected,
            width: request.width,
            path: config.output_path.clone(),
            scratch: self.scratch,
        })
    }
}

impl LibObsBackend {
    pub fn isolated_choices(
        &self,
        scenes: &[SceneInfo],
        program: Option<&str>,
        scratch: u8,
    ) -> Result<Value> {
        if !(1..=6).contains(&scratch) {
            return Err(Error::Invalid("Select a program audio bus.".into()));
        }
        let mut state = self.isolation.borrow_mut();
        if self.output.is_some() && self.recording_interruption().is_none()
            || state.running.is_some()
        {
            return Err(Error::State("Finish the current recording first.".into()));
        }
        let rate = Rate::read(&self.lib)?;
        let fps = rate.fps();
        let (choices, rows) = choices(self, scenes, program, rate);
        let token = Uuid::new_v4();
        state.catalog = Some(Catalog {
            born: Instant::now(),
            token,
            choices,
            scratch,
        });
        Ok(
            json!({"token":token,"rows":rows,"scratchBus":scratch,"maxSources":MAX_SOURCES,"maxGraphics":MAX_OVERLAYS,
                "fps":fps,"pixelRate":views::PIXEL_RATE,"nativeBudget":views::NATIVE_PIXELS}),
        )
    }

    pub fn prepare_isolated(
        &self,
        request: IsolatedSelection,
        scenes: &[SceneInfo],
        program: Option<&str>,
        config: &RecordingConfig,
    ) -> Result<()> {
        let mut state = self.isolation.borrow_mut();
        state.next = None;
        if state.retry.is_some() {
            return Err(Error::State(
                "Retry saving the last separate layout first.".into(),
            ));
        }
        let prior = state
            .catalog
            .take()
            .ok_or_else(|| Error::State("Choose your feeds again.".into()))?;
        if state.running.is_some() {
            return Err(Error::State("Finish the current recording first.".into()));
        }
        let (now, _) = choices(self, scenes, program, Rate::read(&self.lib)?);
        state.next = Some(prior.plan(request, &now, config)?);
        Ok(())
    }
    pub fn clear_isolated_request(&self) {
        self.isolation.borrow_mut().next = None;
    }
}

#[cfg(test)]
#[path = "pick_review_tests.rs"]
mod review_tests;

#[cfg(test)]
mod selection_tests {
    use super::*;
    fn choices_for_test() -> BTreeMap<String, Choice> {
        [("a", true), ("b", false)]
            .into_iter()
            .map(|(k, visible)| {
                (
                    k.into(),
                    Choice {
                        hash: Some(7),
                        kind: "Camera",
                        approval: approval(visible, "Camera", true),
                        graphic: false,
                        full: visible,
                        name: "Camera".into(),
                        address: 5,
                    },
                )
            })
            .collect()
    }
    fn selection() -> IsolatedSelection {
        IsolatedSelection {
            token: Uuid::nil(),
            sources: vec!["a".into()],
            clean: Some("b".into()),
            width: 1280,
            scratch_bus: 1,
            hidden: vec!["b".into()],
            overlays: vec![],
        }
    }
    fn run(s: IsolatedSelection, changed: bool) -> Result<Plan> {
        let config = RecordingConfig {
            output_path: PathBuf::from(format!("{}.mkv", Uuid::new_v4())),
            container: RecordingContainer::Mkv,
            encoder: VideoEncoder::X264,
            audio_tracks: vec![1, 4],
            fps: 30,
            resolution: [1280, 720],
        };
        let catalog = Catalog {
            born: Instant::now(),
            token: Uuid::nil(),
            choices: choices_for_test(),
            scratch: 1,
        };
        let mut now = choices_for_test();
        if changed {
            now.get_mut("a").unwrap().hash = Some(8);
        }
        catalog.plan(s, &now, &config)
    }
    #[test]
    fn isolated_hidden_cropped_and_desktop_feeds_require_review() {
        for label in ["Window", "Screen", "Game"] {
            assert_eq!(approval(true, label, true), Some("desktop"));
            assert_eq!(approval(false, label, true), Some("off_program"));
        }
        assert_eq!(approval(true, "Camera", true), None);
        assert_eq!(approval(true, "Camera", false), Some("uncropped"));
        assert_eq!(approval(false, "Camera", true), Some("off_program"));
    }

    #[test]
    fn isolated_rebinding_detects_hidden_device_fields_and_reconnects() {
        let settings = json!({"devices":[{"host":"local","selector":4}],"size":"hd"});
        let approved = Some(fingerprint(&settings));
        assert!(!rebound(approved, &settings, false));
        assert!(rebound(approved, &settings, true));
        let changed = json!({"devices":[{"host":"local","selector":5}],"size":"hd"});
        assert!(rebound(approved, &changed, false));
        assert!(rebound(approved, &json!({}), false));
        assert!(!rebound(None, &json!({"color":123}), false));
    }

    #[test]
    fn isolated_consent_is_per_feed_per_take_and_checks_input_identity() {
        assert!(run(selection(), false).is_ok());
        assert!(run(selection(), true).is_err());
        for i in 0..7 {
            let mut s = selection();
            match i {
                0 => s.hidden.clear(),
                1 => s.sources.push("a".into()),
                2 => s.sources.push("b".into()),
                3 => s.scratch_bus = 4,
                4 => s.token = Uuid::new_v4(),
                5 => s.hidden.push("a".into()),
                _ => s.sources.push("nonexistent".into()),
            }
            assert!(run(s, false).is_err());
        }
        assert!(
            serde_json::from_value::<IsolatedSelection>(json!({"token":Uuid::nil(),
            "sources":["a"],"width":1280,"hidden":[],"scratchBus":1,"path":"capture.mkv"}))
            .is_err()
        );
        for raw in [
            "C:\\video\\clip",
            "usb#vid_04",
            "rtmp://abc",
            "api_key=abc",
            "camera@home",
        ] {
            assert!(public_text(raw, 100).is_none());
        }
    }
}
