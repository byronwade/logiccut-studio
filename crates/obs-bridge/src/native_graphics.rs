//! A transparent RGBA input rendered by the local Studio web surface.
//!
//! The host owns composition, timing and capture. The web surface only sends
//! a replacement frame when the content changes. No browser/Qt plugin or
//! screenshot of the operator's UI enters Program.
use super::*;
use std::ffi::{c_char, c_void};

pub const GRAPHIC_ID: &str = "logiccut_graphic";
const MAX_PIXELS: u64 = 3840 * 2160;
unsafe extern "C" fn name(_: *mut c_void) -> *const c_char {
    c"LogicCut graphic".as_ptr()
}
// Asynchronous capture inputs discard stale frames before first visibility.
// Graphics have different semantics. Give each source its own persistent
// texture, shared by every scene and replaced only when the picture changes.
use std::sync::{OnceLock,atomic::{AtomicPtr,AtomicU64,Ordering}};
type Tex = *mut ffi::gs_texture_t;
type Blend = ffi::gs_blend_type;
struct Gpu {
    enter: unsafe extern "C" fn(),
    leave: unsafe extern "C" fn(),
    release: unsafe extern "C" fn(Tex),
    draw: unsafe extern "C" fn(Tex,i32,i32,u32,u32,bool),
    push: unsafe extern "C" fn(),
    pop: unsafe extern "C" fn(),
    blend: unsafe extern "C" fn(Blend,Blend,Blend,Blend),
}
const EXPRESSIONS:usize=12;
struct Voice {
    reading: Option<std::sync::Weak<MeterReading>>,
    muted: Option<Arc<std::sync::atomic::AtomicBool>>,
    floor: f32,
    epoch: Instant,
    release: Option<(Instant,f32)>,
}
impl Voice{
    fn expression(&mut self,now:Instant)->usize{
        let muted=self.muted.as_ref().is_none_or(|flag|flag.load(Ordering::Acquire));
        let sample=self.reading.as_ref().and_then(|m|m.upgrade())
            .and_then(|m|m.try_lock().ok().and_then(|s|*s));
        // One short release tail smooths syllables. Reusing the mixer’s
        // one-second peak hold would make the mouth appear stuck open.
        let mut db=-96_f32;
        if !muted {
            if let Some(s)=sample.filter(|s|now.saturating_duration_since(s.at)<Duration::from_millis(170)){
                if s.peak>self.floor {
                    db=s.peak;
                    if self.release.is_none_or(|(at,old)|s.at>=at&&s.peak>old-195.*s.at.saturating_duration_since(at).as_secs_f32()){
                        self.release=Some((s.at,s.peak));
                    }
                }
            }
            if let Some((at,peak))=self.release{
                db=db.max(peak-195.*now.saturating_duration_since(at).as_secs_f32());
            }
        }else{self.release=None;}
        let stage=((db-self.floor)/(-9.-self.floor).max(8.)*5.).ceil().clamp(0.,5.) as usize;
        let blink=now.saturating_duration_since(self.epoch).as_millis()%3850>=3720;
        stage+if blink{6}else{0}
    }
}
enum Motion {
    Voice(Voice),
    Timer { until_ms:u64, width:i32, hours:bool },
}
// The five or eight glyphs use persistent textures. Render runs on the
// OBS graphics clock even while Windows throttles a minimized webview.
fn digits(ms:u64) -> [usize;8] {
    let sec=ms.div_ceil(1000).min(86400) as usize;
    [sec/36000,sec/3600%10,10,sec/600%6,sec/60%10,10,sec/10%6,sec%10]
}
#[derive(Default)]
struct Graphic {
    size: AtomicU64,
    texture: [AtomicPtr<ffi::gs_texture_t>;EXPRESSIONS],
    motion:Mutex<Option<Motion>>,
    api: OnceLock<Gpu>,
}
unsafe extern "C" fn create(_: *mut ffi::obs_data_t, _: *mut ffi::obs_source_t) -> *mut c_void {
    Box::into_raw(Box::<Graphic>::default()).cast()
}
unsafe extern "C" fn destroy(data: *mut c_void) {
    if data.is_null(){return;}
    // SAFETY: libobs calls destroy once, after the last source reference.
    // Each pointer belongs to the loaded library for this source's lifetime.
    let context=unsafe{Box::from_raw(data.cast::<Graphic>())};
    if let Some(api)=context.api.get(){
        unsafe{(api.enter)();}
        for tex in &context.texture{
            let tex=tex.load(Ordering::Acquire);
            if !tex.is_null(){unsafe{(api.release)(tex);}}
        }
        unsafe{(api.leave)();}
    }
}
unsafe extern "C" fn width(data:*mut c_void)->u32{
    unsafe{data.cast::<Graphic>().as_ref()}.map_or(0,|g|(g.size.load(Ordering::Acquire)>>32)as u32)
}
unsafe extern "C" fn height(data:*mut c_void)->u32{
    unsafe{data.cast::<Graphic>().as_ref()}.map_or(0,|g|g.size.load(Ordering::Acquire) as u32)
}
unsafe extern "C" fn render(data:*mut c_void,_:*mut ffi::gs_effect_t){
    // SAFETY: the graphics thread holds the graphics context for this
    // callback. A texture can only be swapped or freed under the same lock.
    let Some(g)=(unsafe{data.cast::<Graphic>().as_ref()})else{return;};
    let Some(api)=g.api.get()else{return;};
    let Ok(mut motion)=g.motion.try_lock() else{return};
    let draw=|n:usize,x:i32| {
        let tex=g.texture[n].load(Ordering::Acquire);
        if !tex.is_null(){unsafe{(api.draw)(tex,x,0,0,0,false);}}
    };
    // Canvas getImageData supplies straight RGBA. Blend RGB with source
    // alpha and preserve alpha coverage when rendered into a nested scene.
    unsafe{
        (api.push)();
        (api.blend)(ffi::GS_BLEND_SRCALPHA,ffi::GS_BLEND_INVSRCALPHA,ffi::GS_BLEND_ONE,ffi::GS_BLEND_INVSRCALPHA);
        match motion.as_mut(){
            Some(Motion::Timer{until_ms,width,hours})=>{
                let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default().as_millis() as u64;
                let glyphs=digits(until_ms.saturating_sub(now));
                for (step,&n) in glyphs[if *hours{0}else{3}..].iter().enumerate(){
                    draw(n,*width*(step as i32));
                }
            },
            Some(Motion::Voice(v))=>draw(v.expression(Instant::now()),0),
            None=>draw(0,0)
        }
        (api.pop)();
    }
}

pub fn check_frame(width:u32, height:u32, length:usize) -> Result<()> {
    let pixels = u64::from(width)*u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS || width > 4096 || height > 4096 || pixels*4 != length as u64 {
        return Err(Error::Invalid("Graphic must be an RGBA frame, up to 3840 × 2160.".into()));
    }
    Ok(())
}

impl LibObsBackend {
    pub(super) fn register_graphics(&self) -> Result<()> {
        let register=optional!(self.lib,obs_register_source_s);
        // SAFETY: OBS's C registration API copies this zero-initialized POD
        // struct, null callbacks mean "not provided". All callbacks and strings
        // used by this source have static lifetime. No frontend handles cross.
        unsafe {
            let mut info:ffi::obs_source_info=std::mem::zeroed();
            info.id=c"logiccut_graphic".as_ptr();
            info.type_=ffi::OBS_SOURCE_TYPE_INPUT;
            info.output_flags=ffi::OBS_SOURCE_VIDEO|ffi::OBS_SOURCE_SRGB;
            info.get_width=Some(width);
            info.get_height=Some(height);
            info.video_render=Some(render);
            info.get_name=Some(name);
            info.create=Some(create);
            info.destroy=Some(destroy);
            register(&info,std::mem::size_of::<ffi::obs_source_info>());
        }
        Ok(())
    }
    pub fn push_graphic(&self,id:&str,width:u32,height:u32,bytes:&mut [u8]) -> Result<()> {
        self.upload_planes(id,width,height,bytes,None)
    }
    pub fn push_voice(&self,id:&str,width:u32,height:u32,bytes:&[u8],voice:&str,floor:f32)->Result<()>{
        let meter=self.meters.get(voice);
        self.upload_planes(id,width,height,bytes,Some(Motion::Voice(Voice{
            reading:meter.map(|m|Arc::downgrade(&m.reading)),muted:meter.map(|m|m.muted.clone()),
            floor:floor.clamp(-64.,-12.),epoch:Instant::now(),release:None,
        })))
    }
    pub fn push_timer(&self,id:&str,width:u32,height:u32,bytes:&[u8],until_ms:u64,hours:bool)->Result<()> {
        self.upload_planes(id,width,height,bytes,Some(Motion::Timer{until_ms,width:width as i32,hours}))
    }
    fn upload_planes(&self,id:&str,width:u32,height:u32,bytes:&[u8],motion:Option<Motion>) -> Result<()> {
        let count=if motion.is_some(){EXPRESSIONS}else{1};
        let columns=match &motion{Some(Motion::Timer{hours:true,..})=>8,Some(Motion::Timer{..})=>5,_=>1};
        let shown=width.saturating_mul(columns);
        if shown>4096{return Err(Error::Invalid("Use smaller countdown digits.".into()));}
        if !bytes.len().is_multiple_of(count)||bytes.len()>MAX_PIXELS as usize*4{return Err(Error::Invalid("Wrong graphic plane count.".into()));}
        let stride=bytes.len()/count;
        check_frame(width,height,stride)?;
        let ptr = self.source(id)?;
        let get=optional!(self.lib,obs_obj_get_data);
        let create=optional!(self.lib,gs_texture_create);
        let write=optional!(self.lib,gs_texture_set_image);
        let api=Gpu{
            enter:optional!(self.lib,obs_enter_graphics),
            leave:optional!(self.lib,obs_leave_graphics),
            release:optional!(self.lib,gs_texture_destroy),
            push:optional!(self.lib,gs_blend_state_push),
            pop:optional!(self.lib,gs_blend_state_pop),
            draw:optional!(self.lib,obs_source_draw),
            blend:optional!(self.lib,gs_blend_function_separate),
        };
        // SAFETY: the capture owner keeps the source alive. Check the id
        // before interpreting our plugin data. Every fallible symbol lookup
        // occurs before entering the graphics context. Both uploads are
        // synchronous copies of a checked, tightly packed RGBA plane.
        unsafe {
            let kind=(self.lib.obs_source_get_id)(ptr);
            if kind.is_null() || CStr::from_ptr(kind) != c"logiccut_graphic" {
                return Err(Error::Invalid("Select a LogicCut graphic.".into()));
            }
            let g=get(ptr.cast()).cast::<Graphic>().as_ref().ok_or_else(||Error::Native("Graphic context unavailable.".into()))?;
            let api=g.api.get_or_init(||api);
            let size=(u64::from(shown)<<32)|u64::from(height);
            (api.enter)();
            let same=g.size.load(Ordering::Acquire)==size&&
                matches!((&*g.motion.lock().unwrap_or_else(|e|e.into_inner()),&motion),
                    (Some(Motion::Timer{..}),Some(Motion::Timer{..})) |
                    (Some(Motion::Voice(_)),Some(Motion::Voice(_))) | (None,None));
            let mut ready=true;
            // Allocate every replacement before swapping any existing
            // texture. A failed resize must keep the complete old picture.
            let mut allocated=[std::ptr::null_mut();EXPRESSIONS];
            for (n,plane) in bytes.chunks_exact(stride).enumerate(){
                if same&&!g.texture[n].load(Ordering::Acquire).is_null(){continue;}
                let mut data=plane.as_ptr();
                allocated[n]=create(width,height,ffi::GS_RGBA,1,&mut data,ffi::GS_DYNAMIC);
                if allocated[n].is_null(){ready=false;break;}
            }
            if ready{
                for (n,texture) in allocated.into_iter().enumerate(){
                    if n<count&&texture.is_null(){
                        write(g.texture[n].load(Ordering::Acquire),bytes.as_ptr().add(stride*n),width*4,false);
                    }else{
                        let old=g.texture[n].swap(texture,Ordering::AcqRel);
                        if !old.is_null(){(api.release)(old);}
                    }
                }
                *g.motion.lock().unwrap_or_else(|e|e.into_inner())=motion;
                g.size.store(size,Ordering::Release);
            }else{
                for tex in allocated.into_iter().filter(|t|!t.is_null()){(api.release)(tex);}
            }
            (api.leave)();
            if !ready{return Err(Error::Native("Could not allocate the graphic texture.".into()));}
        }
        Ok(())
    }
    pub fn item_geometry(&self,id:&str) -> Result<Value> {
        let raw=*self.items.get(id).ok_or_else(||Error::NotFound("Scene layer".into()))?;
        let get=optional!(self.lib,obs_sceneitem_get_source);
        let width=optional!(self.lib,obs_source_get_width);
        let height=optional!(self.lib,obs_source_get_height);
        let info=optional!(self.lib,obs_sceneitem_get_info2);
        // SAFETY: looked up on the owner thread, raw lives in the scene map.
        unsafe {
            let source=get(raw);
            if source.is_null(){return Err(Error::NotFound("Layer source".into()));}
            let mut transform:ffi::obs_transform_info=std::mem::zeroed();
            info(raw,&mut transform);
            Ok(json!({"width":width(source),"height":height(source),"alignment":transform.alignment}))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countdown_ceil_and_rollover(){
        assert_eq!(digits(0),[0,0,10,0,0,10,0,0]);
        assert_eq!(digits(1),[0,0,10,0,0,10,0,1]);
        assert_eq!(digits(3_599_001),[0,1,10,0,0,10,0,0]);
        assert_eq!(digits(3_599_000),[0,0,10,5,9,10,5,9]);
        assert_eq!(digits(u64::MAX),[2,4,10,0,0,10,0,0]);
    }
    #[test]
    fn voice_tracks_new_peaks_releases_quickly_and_honors_mute(){
        let now=Instant::now();
        let reading=Arc::new(Mutex::new(Some(MeterSample::update(None,-12.,now))));
        let muted=Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut v=Voice{reading:Some(Arc::downgrade(&reading)),muted:Some(muted.clone()),epoch:now,release:None,floor:-45.};
        assert_eq!(v.expression(now),5);
        muted.store(true,Ordering::Release);assert_eq!(v.expression(now),0);
        muted.store(false,Ordering::Release);assert_eq!(v.expression(now),5);
        *reading.lock().unwrap()=Some(MeterSample::update(None,-96.,now+Duration::from_millis(10)));
        assert!(v.expression(now+Duration::from_millis(80))<5);
        assert_eq!(v.expression(now+Duration::from_millis(200)),0);
    }
    #[test]
    fn reject_partial_or_excessive_planes(){
        assert!(check_frame(3840,2160,3840*2160*4).is_ok());
        assert!(check_frame(0,2160,0).is_err());
        assert!(check_frame(256,200,256*200*3).is_err());
        assert!(check_frame(u32::MAX,u32::MAX,4).is_err());
    }
}
