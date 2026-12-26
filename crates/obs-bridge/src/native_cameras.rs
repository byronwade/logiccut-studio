use super::*;

unsafe fn string(value: *const std::ffi::c_char) -> String {
    if value.is_null() {
        String::new()
    } else {
        CStr::from_ptr(value).to_string_lossy().into_owned()
    }
}

// Fields drop in order. Detach the callback before releasing the private input.
// This source is never added to a scene, a monitoring output or a recording bus.
pub(super) struct MicCheck {
    meter: SourceMeter,
    _input: Owned<ffi::obs_source_t>,
    device: String,
    started: Instant,
}

impl LibObsBackend {
    pub fn expire_mic_test(&mut self) {
        if self
            .mic_test
            .as_ref()
            .is_some_and(|test| test.started.elapsed() >= Duration::from_secs(60))
        {
            self.mic_test.take();
        }
    }
    pub fn mic_reading(&self) -> Value {
        let Some(test) = &self.mic_test else {
            return Value::Null;
        };
        let reading = test.meter.reading.lock().ok().and_then(|v| *v);
        let mut result = reading
            .map(|r| r.telemetry(Instant::now()))
            .unwrap_or_else(|| json!({"available":false, "db":null}));
        result["device_id"] = json!(test.device);
        result["remaining"] = json!(60u64.saturating_sub(test.started.elapsed().as_secs()));
        result
    }

    fn test_microphone(&mut self, args: &Value) -> Result<Value> {
        self.mic_test.take();
        if args["stop"] == true {
            return Ok(Value::Null);
        }
        let device = args["device_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::Invalid("Select a microphone".into()))?;
        if !self
            .device_list("wasapi_input_capture", "device_id")?
            .iter()
            .any(|m| m["device_id"] == device)
        {
            return Err(Error::Invalid(
                "Microphone disconnected. Choose another input.".into(),
            ));
        }
        let data = Data::new(&self.lib, &json!({"device_id":device}))?;
        let input = Owned::new(
            unsafe {
                (optional!(self.lib, obs_source_create_private))(
                    c"wasapi_input_capture".as_ptr(),
                    c"LogicCut microphone test".as_ptr(),
                    data.raw,
                )
            },
            self.lib.obs_source_release,
        );
        if input.raw.is_null() {
            return Err(Error::Native("Cannot open this microphone".into()));
        }
        unsafe {
            (self.lib.obs_source_set_audio_mixers)(input.raw, 0);
        }
        let meter = SourceMeter::new(self.lib.clone(), input.raw, MIC_TEST, &self.levels)
            .ok_or_else(|| Error::Native("No level meter available for this input".into()))?;
        self.mic_test = Some(MicCheck {
            meter,
            _input: input,
            device: device.into(),
            started: Instant::now(),
        });
        Ok(self.mic_reading())
    }

    // Enumerate type properties. Do not open an input just to populate a menu.
    fn device_list(&self, kind: &str, key: &str) -> Result<Vec<Value>> {
        let destroy = optional!(self.lib, obs_properties_destroy);
        let props = unsafe { (optional!(self.lib, obs_get_source_properties))(c(kind)?.as_ptr()) };
        let _props = Owned::new(props, destroy);
        self.read_options(props, key, false)
    }

    fn camera_options(&self, args: &Value) -> Result<Value> {
        let destroy = optional!(self.lib, obs_properties_destroy);
        let raw =
            unsafe { (optional!(self.lib, obs_get_source_properties))(c"dshow_input".as_ptr()) };
        let props = Owned::new(raw, destroy);
        let device = args["device_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::Invalid("Select a camera".into()))?;
        if !self
            .read_options(props.raw, "video_device_id", false)?
            .iter()
            .any(|m| m["device_id"] == device)
        {
            return Err(Error::Invalid("Camera is no longer connected".into()));
        }
        let data = Data::new(
            &self.lib,
            &json!({"video_device_id":device,"res_type":1,
            "resolution":args["resolution"].as_str().unwrap_or(""),"frame_interval":-1,"video_format":0}),
        )?;
        unsafe { (optional!(self.lib, obs_properties_apply_settings))(props.raw, data.raw) };
        Ok(
            json!({"resolutions":self.read_options(props.raw,"resolution",false)?,
            "rates":self.read_options(props.raw,"frame_interval",true)?,
            "audio_modes":self.read_options(props.raw,"audio_output_mode",true)?,
            "audio_devices":self.read_options(props.raw,"audio_device_id",false)?}),
        )
    }

    fn activate_droidcam(&self, source_id: &str, activate: bool) -> Result<Value> {
        let raw = self.source(source_id)?;
        if unsafe { string((self.lib.obs_source_get_id)(raw)) } != "droidcam_obs" {
            return Err(Error::Invalid("DroidCam source required".into()));
        }
        let settings = unsafe { (optional!(self.lib, obs_source_get_settings))(raw) };
        let _settings = Owned::new(settings, self.lib.obs_data_release);
        if settings.is_null() {
            return Err(Error::Native("DroidCam settings unavailable".into()));
        }
        let current =
            unsafe { (optional!(self.lib, obs_data_get_bool))(settings, c("activated")?.as_ptr()) };
        let width = unsafe { (optional!(self.lib, obs_source_get_width))(raw) };
        // The plugin's Activate button is a toggle, even though its property
        // name stays the same. Repeated clicks were deactivating live sources.
        if !activation_needed(current, activate, width) {
            return Ok(json!({"activate":activate,"already_in_state":true,"buttons_clicked":[]}));
        }
        // Resolve every symbol before allocating properties so errors cannot leak them.
        let properties = optional!(self.lib, obs_source_properties);
        let destroy = optional!(self.lib, obs_properties_destroy);
        let first = optional!(self.lib, obs_properties_first);
        let next = optional!(self.lib, obs_property_next);
        let name = optional!(self.lib, obs_property_name);
        let kind = optional!(self.lib, obs_property_get_type);
        let get = optional!(self.lib, obs_properties_get);
        let click = optional!(self.lib, obs_property_button_clicked);
        let props = unsafe { properties(raw) };
        let _properties = Owned::new(props, destroy);
        if props.is_null() {
            return Err(Error::Native("DroidCam properties unavailable".into()));
        }
        let mut names = vec![];
        let mut buttons = vec![];
        let mut p = unsafe { first(props) };
        while !p.is_null() {
            let key = unsafe { string(name(p)) };
            if unsafe { kind(p) } == ffi::OBS_PROPERTY_BUTTON {
                buttons.push(key.clone());
            }
            names.push(key);
            if !unsafe { next(&mut p) } {
                break;
            }
        }
        drop(_properties);
        let mut clicked = vec![];
        // Device discovery is an explicit user action. USB discovery can block
        // inside the plugin; never run it on the timed Wi-Fi reconnect path.
        // Reacquire properties after each callback, which may rebuild them.
        for key in &buttons {
            if !activation_button(key, activate) {
                continue;
            }
            let key_c = c(key)?;
            let props = unsafe { properties(raw) };
            let _properties = Owned::new(props, destroy);
            if props.is_null() {
                return Err(Error::Native("DroidCam properties unavailable".into()));
            }
            let p = unsafe { get(props, key_c.as_ptr()) };
            if !p.is_null() && unsafe { kind(p) } == ffi::OBS_PROPERTY_BUTTON {
                unsafe { click(p, raw.cast()) };
                clicked.push(key.clone());
            }
        }
        Ok(
            json!({"property_names":names,"button_names":buttons,"buttons_clicked":clicked,"activate":activate}),
        )
    }

    /// Turn on a DirectShow camera that was created with "active" off. The
    /// plugin's button is a toggle, so the caller must know that it is off.
    fn start_camera(&self, source_id: &str) -> Result<Value> {
        let raw = self.source(source_id)?;
        if unsafe { string((self.lib.obs_source_get_id)(raw)) } != "dshow_input" {
            return Err(Error::Invalid("Camera source required".into()));
        }
        if unsafe { (optional!(self.lib, obs_source_get_width))(raw) } != 0 {
            return Ok(json!({"started":false}));
        }
        let get = optional!(self.lib, obs_properties_get);
        let kind = optional!(self.lib, obs_property_get_type);
        let click = optional!(self.lib, obs_property_button_clicked);
        let destroy = optional!(self.lib, obs_properties_destroy);
        let props = unsafe { (optional!(self.lib, obs_source_properties))(raw) };
        let _properties = Owned::new(props, destroy);
        if props.is_null() {
            return Err(Error::Native("Camera settings are unavailable".into()));
        }
        let button = unsafe { get(props, c"activate".as_ptr()) };
        if button.is_null() || unsafe { kind(button) } != ffi::OBS_PROPERTY_BUTTON {
            return Err(Error::Native("This camera can't be turned on from Studio".into()));
        }
        unsafe { click(button, raw.cast()) };
        Ok(json!({"started":true}))
    }

    pub fn camera_status(&self, source_id: &str) -> Result<Value> {
        let raw = self.source(source_id)?;
        Ok(
            json!({"active":unsafe {(optional!(self.lib, obs_source_active))(raw)},
                    "showing":unsafe {(optional!(self.lib, obs_source_showing))(raw)},
                    "width":unsafe {(optional!(self.lib, obs_source_get_width))(raw)},
                    "height":unsafe {(optional!(self.lib, obs_source_get_height))(raw)}}),
        )
    }

    fn input_loaded(&self, expected: &str) -> Result<bool> {
        let enumerate = optional!(self.lib, obs_enum_input_types);
        let mut i = 0;
        let mut id = ptr::null();
        while unsafe { enumerate(i, &mut id) } {
            if unsafe { string(id) } == expected {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn property_list(&self, source: *mut ffi::obs_source_t, key: &str) -> Result<Vec<Value>> {
        let destroy = optional!(self.lib, obs_properties_destroy);
        let props = unsafe { (optional!(self.lib, obs_source_properties))(source) };
        let _properties = Owned::new(props, destroy);
        self.read_options(props, key, false)
    }
    fn read_options(
        &self,
        props: *mut ffi::obs_properties_t,
        key: &str,
        numeric: bool,
    ) -> Result<Vec<Value>> {
        let get = optional!(self.lib, obs_properties_get);
        let count = optional!(self.lib, obs_property_list_item_count);
        let name = optional!(self.lib, obs_property_list_item_name);
        let value = optional!(self.lib, obs_property_list_item_string);
        if props.is_null() {
            return Ok(vec![]);
        }
        let key = c(key)?;
        let property = unsafe { get(props, key.as_ptr()) };
        let mut result = vec![];
        if !property.is_null() {
            for i in 0..unsafe { count(property) } {
                if self
                    .lib
                    .optional
                    .obs_property_list_item_disabled
                    .is_some_and(|f| unsafe { f(property, i) })
                {
                    continue;
                }
                let label = unsafe { string(name(property, i)) };
                if numeric {
                    let val =
                        unsafe { (optional!(self.lib, obs_property_list_item_int))(property, i) };
                    result.push(json!({"value":val,"name":label}));
                    continue;
                }
                let id = unsafe { string(value(property, i)) };
                if !id.is_empty() {
                    result.push(json!({"device_id":id,"name":label}));
                }
            }
        }
        Ok(result)
    }

    pub(super) fn camera_feature(&mut self, op: &str, args: &Value) -> Result<Value> {
        match op {
            "phase4_test_microphone" => self.test_microphone(args),
            "phase4_camera_options" => self.camera_options(args),
            "phase4_list_microphones" => {
                Ok(json!({"microphones":self.device_list("wasapi_input_capture","device_id")?}))
            }
            "phase4_audio_apps" => {
                let id="wasapi_process_output_capture";
                if !self.input_loaded(id)? {
                    return Err(Error::Native("Application audio needs the OBS Windows audio plugin on Windows 10 version 2004 or newer.".into()));
                }
                Ok(json!({"windows":self.device_list(id,"window")?}))
            }
            "phase4_windows" => Ok(json!({"windows":self.device_list("window_capture","window")?})),
            "phase4_list_cameras" => {
                if args["refresh"].as_bool().unwrap_or(false) {
                    self.ensure_module("droidcam-obs")?;
                }
                let dshow_loaded = self.input_loaded("dshow_input")?;
                let droidcam_loaded = self.input_loaded("droidcam_obs")?;
                let mut cameras = vec![];
                if dshow_loaded {
                    cameras = self.device_list("dshow_input", "video_device_id")?;
                    for camera in &mut cameras {
                        camera["kind"] = json!("dshow_input");
                    }
                }
                let droid = self.sources.values().copied().find(|raw| unsafe {
                    string((self.lib.obs_source_get_id)(*raw)) == "droidcam_obs"
                });
                let devices = if let Some(raw) = droid {
                    self.property_list(raw, "device_list")?
                } else {
                    vec![]
                };
                if droidcam_loaded {
                    cameras.insert(0,json!({"device_id":"droidcam_obs","name":"iPhone Main (DroidCam)","kind":"droidcam_obs"}));
                }
                let mut monitors = vec![];
                if self.input_loaded("monitor_capture")? {
                    monitors = self
                        .device_list("monitor_capture", "monitor_id")?
                        .into_iter()
                        .filter(|m| m["device_id"] != "DUMMY")
                        .collect();
                    cameras.push(json!({"device_id":"monitor_capture","name":"Display Capture","kind":"monitor_capture"}));
                }
                Ok(
                    json!({"obs_live":true,"dshow_loaded":dshow_loaded,"droidcam_loaded":droidcam_loaded,
                    "droidcam_source_created":droid.is_some(),"connected_cameras":cameras,"droidcam_devices":devices,"display_monitors":monitors,
                    "module_failures":self.module_failures}),
                )
            }
            "phase4_camera_status" => {
                self.camera_status(args["source_id"].as_str().unwrap_or_default())
            }
            "phase4_start_camera" => {
                self.start_camera(args["source_id"].as_str().unwrap_or_default())
            }
            "phase4_activate_droidcam" => {
                let activate = args["activate"]
                    .as_bool()
                    .ok_or_else(|| Error::Invalid("activate must be a boolean".into()))?;
                self.activate_droidcam(args["source_id"].as_str().unwrap_or_default(), activate)
            }
            "phase4_refresh_droidcam" => {
                // USB refresh is user-initiated. A private, inactive discovery
                // source can list phones before one has been added to Program.
                let _temporary;
                let raw = if let Some(id)=args["source_id"].as_str(){
                    self.source(id)?
                }else{
                    self.ensure_module("droidcam-obs")?;
                    let data=Data::new(&self.lib,&json!({"activated":false}))?;
                    let ptr=unsafe{(optional!(self.lib,obs_source_create_private))(c"droidcam_obs".as_ptr(),c"DroidCam discovery".as_ptr(),data.raw)};
                    if ptr.is_null(){return Err(Error::Native("DroidCam plugin unavailable".into()));}
                    _temporary=Owned::new(ptr,self.lib.obs_source_release);
                    ptr
                };
                let properties = optional!(self.lib, obs_source_properties);
                let destroy = optional!(self.lib, obs_properties_destroy);
                let first = optional!(self.lib, obs_properties_first);
                let next = optional!(self.lib, obs_property_next);
                let name = optional!(self.lib, obs_property_name);
                let kind = optional!(self.lib, obs_property_get_type);
                let click = optional!(self.lib, obs_property_button_clicked);
                let get = optional!(self.lib, obs_properties_get);
                let props = unsafe { properties(raw) };
                let owned = Owned::new(props, destroy);
                if props.is_null() {
                    return Err(Error::Native("DroidCam properties unavailable".into()));
                }
                let mut p = unsafe { first(props) };
                let mut names = vec![];
                while !p.is_null() {
                    let key = unsafe { string(name(p)) };
                    if key.to_lowercase().contains("refresh")
                        && unsafe { kind(p) } == ffi::OBS_PROPERTY_BUTTON
                    {
                        names.push(key);
                    }
                    if !unsafe { next(&mut p) } {
                        break;
                    }
                }
                drop(owned);
                let mut clicked = vec![];
                // A refresh callback may rebuild the property list. Never keep an
                // iterator or another property's pointer across that callback.
                for key in names {
                    let key_c = c(&key)?;
                    let props = unsafe { properties(raw) };
                    let _owned = Owned::new(props, destroy);
                    if props.is_null() {
                        return Err(Error::Native("DroidCam properties unavailable".into()));
                    }
                    let p = unsafe { get(props, key_c.as_ptr()) };
                    if !p.is_null() {
                        unsafe {
                            click(p, raw.cast());
                        }
                        clicked.push(key);
                    }
                }
                Ok(json!({"refresh_buttons":clicked,"droidcam_devices":self.property_list(raw,"device_list")?}))
            }
            _ => Err(Error::Invalid(format!("Unknown camera operation {op}"))),
        }
    }
}

fn activation_needed(current: bool, requested: bool, width: u32) -> bool {
    current != requested && (!requested || width == 0)
}

fn activation_button(name: &str, activate: bool) -> bool {
    let name = name.to_lowercase();
    let deactivate = name.contains("deactivate") || name.contains("disconnect");
    if activate {
        !deactivate && (name.contains("activate") || name.contains("connect"))
    } else {
        deactivate
    }
}

#[cfg(test)]
mod tests {
    use super::activation_button;

    #[test]
    fn activation_toggle_is_idempotent_and_never_reconnects_a_sized_source() {
        assert!(!super::activation_needed(true, true, 1920));
        assert!(!super::activation_needed(true, true, 0));
        assert!(!super::activation_needed(false, true, 1920));
        assert!(super::activation_needed(false, true, 0));
        assert!(super::activation_needed(true, false, 1920));
        assert!(!super::activation_needed(false, false, 0));
    }
    #[test]
    fn activation_never_clicks_a_disconnect_button() {
        for name in ["activate", "Connect", "button_activate"] {
            assert!(activation_button(name, true));
            assert!(!activation_button(name, false));
        }
        for name in ["deactivate", "Disconnect", "button_deactivate"] {
            assert!(!activation_button(name, true));
            assert!(activation_button(name, false));
        }
        assert!(!activation_button("refresh", true));
    }
}
