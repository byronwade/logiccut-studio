//! Record only the approved properties. Layout uses the draw matrix after OBS
//! has applied item origin, bounds and placement. Do not copy scene settings.
use super::*;

pub(super) const MAX_EVENTS: usize = 16_000;
const MAX_CUTS: usize = 1024;
const MAX_ART: usize = 512;

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone, Copy, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Edge {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Box2 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rotation: f64,
    flip: bool,
    crop: Edge,
    order: i32,
    pub(super) visible: bool,
    pub(super) canvas: [u32; 2],
}
impl Box2 {
    fn valid(self) -> bool {
        let crop = self.crop;
        self.x.abs() <= 1_000_000.
            && self.y.abs() <= 1_000_000.
            && (0.001..=100_000.).contains(&self.w)
            && (0.001..=100_000.).contains(&self.h)
            && self.rotation.abs() <= 180.
            && self.canvas.into_iter().all(|n| (1..=16384).contains(&n))
            && crop.left.saturating_add(crop.right) < self.canvas[0]
            && crop.top.saturating_add(crop.bottom) < self.canvas[1]
    }
    pub(super) fn inside(self, rate: Rate) -> bool {
        if !self.visible || self.crop != Edge::default() {
            return false;
        }
        let (s, c) = self.rotation.to_radians().sin_cos();
        let dx = (self.w * c.abs() + self.h * s.abs()) * 0.5;
        let dy = (self.w * s.abs() + self.h * c.abs()) * 0.5;
        let cx = self.x + self.w * 0.5;
        let cy = self.y + self.h * 0.5;
        cx - dx >= -0.01
            && cy - dy >= -0.01
            && cx + dx <= rate.width as f64 + 0.01
            && cy + dy <= rate.height as f64 + 0.01
    }
    pub(super) fn frame(rate: Rate, visible: bool) -> Self {
        Self {
            x: 0.,
            y: 0.,
            w: rate.width as f64,
            h: rate.height as f64,
            rotation: 0.,
            flip: false,
            crop: Edge::default(),
            order: 0,
            visible,
            canvas: [rate.width, rate.height],
        }
    }
    pub(super) fn clip(self, encoded: [u32; 2]) -> Value {
        let scale = |n: u32, axis: usize| {
            ((n as f64 * encoded[axis] as f64 / self.canvas[axis].max(1) as f64).round() as u32)
                .min(encoded[axis].saturating_sub(1))
        };
        json!({"x":self.x,"y":self.y,"w":self.w,"h":self.h,"rotation":self.rotation,"mirror":false,"flip":self.flip,
            "fit":"stretch","visible":self.visible,"hidden":!self.visible,"order":self.order,"opacity":1.0,
            "crop":{"left":scale(self.crop.left,0),"top":scale(self.crop.top,1),
                    "right":scale(self.crop.right,0),"bottom":scale(self.crop.bottom,1)}})
    }
}

// Bindgen sees a forward-declared matrix4 in obs.h. OBS graphics/matrix4.h
// specifies four aligned vec4 rows (x, y, z, translation), each four f32.
#[repr(C, align(16))]
struct Draw([f32; 16]);

fn extract(
    m: &[f32; 16],
    rate: Rate,
    canvas: [u32; 2],
    crop: Edge,
    order: i32,
    visible: bool,
) -> Option<Box2> {
    if m.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let w = canvas[0].checked_sub(crop.left)?.checked_sub(crop.right)? as f64;
    let h = canvas[1].checked_sub(crop.top)?.checked_sub(crop.bottom)? as f64;
    let sx = rate.width as f64 / rate.base[0].max(1) as f64;
    let sy = rate.height as f64 / rate.base[1].max(1) as f64;
    let (xx, xy, yx, yy) = (
        m[0] as f64 * sx,
        m[1] as f64 * sy,
        m[4] as f64 * sx,
        m[5] as f64 * sy,
    );
    let (width, height) = (w * xx.hypot(xy), h * yx.hypot(yy));
    if width < 0.01 || height < 0.01 || width > 100_000. || height > 100_000. {
        return None;
    }
    let cx = m[12] as f64 * sx + (w * xx + h * yx) * 0.5;
    let cy = m[13] as f64 * sy + (w * xy + h * yy) * 0.5;
    let round = |v: f64| (v * 1000.).round() / 1000.;
    Some(Box2 {
        x: round(cx - width * 0.5),
        y: round(cy - height * 0.5),
        w: round(width),
        h: round(height),
        rotation: round(xy.atan2(xx).to_degrees()),
        flip: xx * yy < xy * yx,
        crop,
        order,
        visible,
        canvas,
    })
}

pub(super) fn shows_full_picture(backend: &LibObsBackend, item: &SceneItem, rate: Rate) -> bool {
    if item.transform.crop != Crop::default() {
        return false;
    }
    if let Some(value) = geometry(backend, item, rate) {
        return value.inside(rate);
    }
    // A new source can still be waiting for its first draw matrix.
    // Only a known, fully bounded placement can skip full-source review.
    let Some(&raw) = backend.sources.get(&item.source.id) else {
        return false;
    };
    let (w, h) = views::size(&backend.lib, raw);
    let t = &item.transform;
    w > 0
        && h > 0
        && t.bounds_type == BoundsType::None
        && t.rot == 0.0
        && t.visible
        && t.pos[0] >= 0.
        && t.pos[1] >= 0.
        && t.scale[0] > 0.
        && t.scale[1] > 0.
        && t.pos[0] + w as f32 * t.scale[0] <= rate.base[0] as f32
        && t.pos[1] + h as f32 * t.scale[1] <= rate.base[1] as f32
}

fn geometry(backend: &LibObsBackend, item: &SceneItem, rate: Rate) -> Option<Box2> {
    let raw = *backend.items.get(&item.id)?;
    let source = *backend.sources.get(&item.source.id)?;
    if raw.is_null() || source.is_null() {
        return None;
    }
    let lib = &backend.lib;
    let (w, h) = views::size(lib, source);
    let mut matrix = Draw([0.; 16]);
    let mut crop: ffi::obs_sceneitem_crop = unsafe { std::mem::zeroed() };
    // All these objects belong to the capture owner. A detached item is
    // removed from its map before the next owner tick.
    let (order, on) = unsafe {
        (lib.optional.obs_sceneitem_get_draw_transform?)(
            raw,
            ptr::addr_of_mut!(matrix).cast::<ffi::matrix4>(),
        );
        (lib.optional.obs_sceneitem_get_crop?)(raw, &mut crop);
        (
            (lib.optional.obs_sceneitem_get_order_position?)(raw),
            (lib.optional.obs_sceneitem_visible?)(raw),
        )
    };
    let crop = Edge {
        left: crop.left.max(0) as u32,
        top: crop.top.max(0) as u32,
        right: crop.right.max(0) as u32,
        bottom: crop.bottom.max(0) as u32,
    };
    extract(&matrix.0, rate, [w, h], crop, order, on)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Art {
    pub(super) kind: String,
    pub(super) text: String,
    color: String,
    size: u32,
    font: String,
    align: String,
    background: String,
    background_opacity: f64,
    opacity: f64,
}
impl Art {
    fn valid(&self) -> bool {
        let content = match self.kind.as_str() {
            "title" => pick::public_text(&self.text, 256).as_deref() == Some(self.text.as_str()),
            "solid" => self.text.is_empty(),
            _ => false,
        };
        content
            && matches!(self.font.as_str(), "Sans" | "Bold")
            && matches!(self.align.as_str(), "left" | "center" | "right")
            && (8..=512).contains(&self.size)
            && hex(&self.color)
            && hex(&self.background)
            && (0.0..=1.0).contains(&self.background_opacity)
            && (0.0..=1.0).contains(&self.opacity)
    }
}
fn hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}
fn color(v: &Value, default: &str) -> String {
    v.as_str().filter(|s| hex(s)).unwrap_or(default).to_owned()
}
pub(super) fn graphic(s: &Value) -> Option<Art> {
    let shape = match s["template"].as_str()? {
        "shape" if s["shape"].as_str().unwrap_or("Rectangle") == "Rectangle" => true,
        "plain" | "title" | "text" => false,
        _ => return None,
    };
    let solid = shape && s["title"].as_str().is_none_or(|v| v.trim().is_empty());
    let text = if solid {
        String::new()
    } else {
        pick::public_text(s["title"].as_str()?, 256)?
    };
    let title_color = if solid {
        color(&s["accent"], "#ffffff")
    } else {
        color(&s["ink"], "#ffffff")
    };
    let opacity = |k: &str, default: f64| s[k].as_f64().unwrap_or(default).clamp(0., 100.) / 100.;
    Some(Art {
        kind: if solid { "solid" } else { "title" }.into(),
        text,
        color: title_color,
        size: s["fontSize"].as_u64().unwrap_or(64).clamp(8, 512) as u32,
        font: if s["weight"].as_u64().unwrap_or(400) >= 600 {
            "Bold"
        } else {
            "Sans"
        }
        .into(),
        align: match s["align"].as_str() {
            Some("left") => "left",
            Some("right") => "right",
            _ => "center",
        }
        .into(),
        background: color(if shape { &s["accent"] } else { &s["base"] }, "#000000"),
        background_opacity: if shape {
            1.
        } else {
            opacity("backgroundOpacity", 0.)
        },
        opacity: opacity("layerOpacity", 100.) * opacity("opacity", 100.),
    })
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    pub(super) ns: u64,
    pub(super) feed: u8,
    pub(super) place: Box2,
    pub(super) art: Option<usize>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Cut {
    pub(super) ns: u64,
    pub(super) scene: String,
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    pub(super) events: Vec<Change>,
    pub(super) cuts: Vec<Cut>,
    pub(super) art: Vec<Art>,
    pub(super) truncated: bool,
    #[serde(skip)]
    recent: BTreeMap<u8, usize>,
    #[serde(skip)]
    last_ns: u64,
}

impl History {
    /// Validate references and bounded strings before a single shared title
    /// can be expanded into many clips from a local history.
    pub(super) fn valid(&self, roles: &BTreeMap<u8, Role>) -> bool {
        if self.art.len() > MAX_ART
            || self.events.len() > MAX_EVENTS
            || self.cuts.len() > MAX_CUTS
            || !self.art.iter().all(Art::valid)
        {
            return false;
        }
        let mut recent = BTreeMap::new();
        for event in &self.events {
            if event.ns == 0
                || recent
                    .insert(event.feed, event.ns)
                    .is_some_and(|ns| ns >= event.ns)
                || !event.place.valid()
            {
                return false;
            }
            match roles.get(&event.feed) {
                Some(Role::Graphic) if event.art.is_none_or(|index| index < self.art.len()) => {}
                Some(Role::Angle) if event.art.is_none() => {}
                _ => return false,
            }
        }
        self.cuts.iter().all(|cut| {
            cut.ns > 0
                && (cut.scene == "none" || journal::identifier(&cut.scene, "scene", 0) == cut.scene)
        }) && self.cuts.windows(2).all(|pair| pair[0].ns < pair[1].ns)
    }
    fn save(&mut self, ns: u64, feed: u8, place: Box2, art: Option<Art>) {
        let prior = self.recent.get(&feed).copied();
        if let Some(i) = prior {
            let old = &self.events[i];
            if old.place == place && old.art.and_then(|n| self.art.get(n)) == art.as_ref() {
                return;
            }
        }
        let art = if let Some(value) = art {
            if let Some(index) = self.art.iter().position(|v| *v == value) {
                Some(index)
            } else if self.art.len() < MAX_ART {
                self.art.push(value);
                Some(self.art.len() - 1)
            } else {
                self.truncated = true;
                return;
            }
        } else {
            None
        };
        let next = Change {
            ns,
            feed,
            place,
            art,
        };
        if let Some(index) = prior.filter(|&i| self.events[i].ns == ns) {
            self.events[index] = next;
        } else if self.events.len() < MAX_EVENTS {
            self.recent.insert(feed, self.events.len());
            self.events.push(next);
        } else {
            self.truncated = true;
        }
    }
    pub(super) fn sample(
        &mut self,
        backend: &LibObsBackend,
        at: u64,
        job: &Job,
        scene: Option<&SceneInfo>,
        scenes: &[SceneInfo],
        views: &[Camera],
    ) {
        let rate = job.rate;
        if self.truncated || at == 0 || at <= self.last_ns {
            return;
        }
        self.last_ns = at;
        let scene_id = scene
            .map(|s| journal::identifier(&s.id, "scene", 0))
            .unwrap_or_else(|| "none".into());
        if self.cuts.last().is_none_or(|c| c.scene != scene_id) {
            if self.cuts.len() >= MAX_CUTS {
                self.truncated = true;
                return;
            }
            self.cuts.push(Cut {
                ns: at,
                scene: scene_id.into(),
            });
        }
        for row in &job.selected {
            if row.role == Role::Clean
                || views
                    .iter()
                    .any(|v| v.selected.number == row.number && v.problem.is_some())
            {
                continue;
            }
            let active = scene.and_then(|s| s.items.iter().find(|i| i.source.id == row.id));
            // A consented but off-program graphic remains available to reveal
            // in Edit. Read its initial placement once, then hold the latest
            // approved layout while a different scene is on program.
            let prior = self
                .recent
                .get(&row.number)
                .map(|index| &self.events[*index]);
            let item = if active.is_none() && prior.is_none() {
                scenes
                    .iter()
                    .flat_map(|s| &s.items)
                    .find(|i| i.source.id == row.id)
            } else {
                active
            };
            let mut rect = item
                .and_then(|i| geometry(backend, i, rate))
                .unwrap_or_else(|| {
                    let mut last = self
                        .recent
                        .get(&row.number)
                        .map(|n| self.events[*n].place)
                        .unwrap_or_else(|| Box2::frame(rate, false));
                    last.visible = false;
                    last
                });
            if active.is_none() {
                rect.visible = false
            }
            let art = if row.role == Role::Graphic {
                let value = match item {
                    Some(i) => graphic(&i.source.settings),
                    None => prior
                        .and_then(|e| e.art)
                        .and_then(|index| self.art.get(index))
                        .cloned(),
                };
                if value.is_none() {
                    rect.visible = false
                }
                value
            } else {
                None
            };
            self.save(at, row.number, rect, art);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_layout_maps_crop_and_rotation_around_the_editor_center() {
        let rate = Rate {
            base: [1280, 720],
            width: 640,
            height: 360,
            num: 30,
            den: 1,
        };
        let mut m = [0.; 16];
        m[1] = 1.;
        m[4] = -1.;
        m[12] = 300.;
        m[13] = 120.;
        let p = extract(
            &m,
            rate,
            [220, 80],
            Edge {
                left: 20,
                ..Default::default()
            },
            2,
            true,
        )
        .unwrap();
        assert_eq!((p.x, p.y, p.w, p.h, p.rotation), (80., 90., 100., 40., 90.));
        assert_eq!(p.clip([110, 40])["crop"]["left"], 10);
        assert!(!p.flip);
        assert!(!p.inside(rate));
        let mut full = Box2::frame(rate, true);
        assert!(full.inside(rate));
        full.x = -1.;
        assert!(!full.inside(rate));
        full.x = 0.;
        full.rotation = 45.;
        assert!(!full.inside(rate));
        full.rotation = 0.;
        full.crop.left = 1;
        assert!(!full.inside(rate));
        m[4] = 1.;
        assert!(
            extract(&m, rate, [220, 80], Edge::default(), 3, true)
                .unwrap()
                .flip
        );
        assert_eq!(std::mem::size_of::<Draw>(), 64);
        assert_eq!(std::mem::align_of::<Draw>(), 16);
    }
    #[test]
    fn isolated_layout_holds_static_data_and_never_copies_settings() {
        let r = Rate {
            base: [640, 360],
            width: 640,
            height: 360,
            num: 30,
            den: 1,
        };
        let mut h = History::default();
        let title = graphic(
            &json!({"template":"text","title":"On location","device_id":"secret","url":"hidden"}),
        );
        for n in 1..2001 {
            h.save(n, 1, Box2::frame(r, true), title.clone());
        }
        h.save(2001, 1, Box2::frame(r, false), title);
        assert_eq!(h.events.len(), 2);
        assert_eq!(h.art.len(), 1);
        let roles = BTreeMap::from([(1, Role::Graphic)]);
        assert!(h.valid(&roles));
        assert!(!h.valid(&BTreeMap::from([(1, Role::Angle)])));
        h.events[1].art = Some(5);
        assert!(!h.valid(&roles));
        h.events[1].art = Some(0);
        h.art[0].text = "a ".repeat(512);
        assert!(!h.valid(&roles));
        h.art[0].text = "Safe".into();
        h.events[0].place.crop.top = 10_000;
        assert!(!h.valid(&roles));
        assert!(!serde_json::to_string(&h).unwrap().contains("secret"));
        assert!(graphic(&json!({"template":"text","title":"rtmp://private"})).is_none());
    }
}
