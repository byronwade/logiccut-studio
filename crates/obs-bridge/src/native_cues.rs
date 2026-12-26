//! Private sound cue input. The UI decodes local clips off the OBS owner
//! thread. libobs asks for one planar block per audio tick. This callback
//! does no I/O, allocation, waiting or decoding. No desktop playback is needed.
use super::*;
use std::{ffi::{c_char,c_void},sync::{Mutex,OnceLock}};

const SLOT:u32=7; // 0 is Program. 1-6 hold the imported global audio devices.
type Clock=unsafe extern "C" fn()->u64;
#[derive(Default)]
struct Cue{
    clock:OnceLock<Clock>,
    playback:Mutex<Voices>,
}
#[derive(Default)]
struct Voices{
    sounds:[Option<Voice>;4],
    next:usize,
    timestamp:u64,
}
struct Voice{
    stereo:Arc<[f32]>,
    cursor:usize,
    gain:f32,
    id:u8,
}
impl Voices{
    fn start(&mut self,stereo:Arc<[f32]>,gain:f32,id:u8){
        let at=self.sounds.iter().position(|s|s.as_ref().is_some_and(|v|v.id==id))
            .or_else(||self.sounds.iter().position(|s|s.as_ref().is_none_or(|v|v.cursor>=v.stereo.len())))
            .unwrap_or(self.next);
        self.sounds[at]=Some(Voice{stereo,cursor:0,gain,id});
        self.next=(at+1)%self.sounds.len();
    }
    fn write(&mut self,left:&mut [f32],right:&mut [f32]){
        for v in self.sounds.iter_mut().flatten(){
            if v.cursor>=v.stereo.len(){continue;}
            for ((l,r),pair) in left.iter_mut().zip(right.iter_mut()).zip(v.stereo[v.cursor..].chunks_exact(2)){
                *l+=pair[0]*v.gain;
                *r+=pair[1]*v.gain;
                v.cursor+=2;
            }
        }
        for v in left.iter_mut().chain(right){*v=v.clamp(-1.,1.);}
    }
}
unsafe extern "C" fn name(_: *mut c_void)->*const c_char{c"LogicCut sound cues".as_ptr()}
unsafe extern "C" fn create(_: *mut ffi::obs_data_t,_:*mut ffi::obs_source_t)->*mut c_void{
    Box::into_raw(Box::<Cue>::default()).cast()
}
unsafe extern "C" fn destroy(data:*mut c_void){
    if !data.is_null(){drop(unsafe{Box::from_raw(data.cast::<Cue>())});}
}
unsafe extern "C" fn audio_mix(data:*mut c_void,ts:*mut u64,output:*mut ffi::audio_output_data,channels:usize,rate:usize)->bool{
    if channels!=2||rate!=48_000||ts.is_null(){return false;}
    // SAFETY: libobs owns both zeroed channel buffers exclusively for this
    // block. The context remains alive through the last callback.
    let Some(cue)=(unsafe{data.cast::<Cue>().as_ref()})else{return false;};
    let Some(out)=(unsafe{output.as_mut()})else{return false;};
    let Some(clock)=cue.clock.get()else{return false;};
    let (l,r)=(out.data[0],out.data[1]);
    if l.is_null()||r.is_null()||l==r{return false;}
    let Ok(mut state)=cue.playback.try_lock()else{return false;};
    let n=ffi::AUDIO_OUTPUT_FRAMES as usize;
    let now=unsafe{clock()};
    if state.timestamp.abs_diff(now)>120_000_000{state.timestamp=now;}
    unsafe{*ts=state.timestamp;}
    state.timestamp=state.timestamp.wrapping_add(1_000_000_000*n as u64/rate as u64);
    let left=unsafe{std::slice::from_raw_parts_mut(l,n)};
    let right=unsafe{std::slice::from_raw_parts_mut(r,n)};
    state.write(left,right);
    true
}
impl LibObsBackend{
    pub(super) fn register_cues(&self)->Result<()>{
        let register=optional!(self.lib,obs_register_source_s);
        // SAFETY: OBS copies the descriptor. All callback and ID pointers
        // have static lifetime. Unused optional callbacks are null.
        unsafe{
            let mut info:ffi::obs_source_info=std::mem::zeroed();
            info.id=c"logiccut_cues".as_ptr();
            info.type_=ffi::OBS_SOURCE_TYPE_INPUT;
            info.output_flags=ffi::OBS_SOURCE_AUDIO;
            info.get_name=Some(name);info.create=Some(create);info.destroy=Some(destroy);
            info.audio_mix=Some(audio_mix);
            register(&info,std::mem::size_of_val(&info));
        }
        Ok(())
    }
    fn cues(&mut self)->Result<&Cue>{
        let get=optional!(self.lib,obs_obj_get_data);
        let create=optional!(self.lib,obs_source_create_private);
        let clock=optional!(self.lib,os_gettime_ns);
        // SAFETY: this field holds the only native owner handle we create
        // for the registered private input. It never points to a user layer.
        if self.cue_input.is_null(){
            let source=unsafe{create(c"logiccut_cues".as_ptr(),c"Studio sound cues".as_ptr(),ptr::null_mut())};
            if source.is_null(){return Err(Error::Native("Unable to start the soundboard.".into()));}
            unsafe{
                (self.lib.obs_source_set_audio_mixers)(source,1|(1<<5));
                (self.lib.obs_set_output_source)(SLOT,source);
            }
            self.cue_input=source;
        }
        let cue=unsafe{get(self.cue_input.cast()).cast::<Cue>().as_ref()}.ok_or_else(||Error::Native("Soundboard is unavailable.".into()))?;
        let _=cue.clock.set(clock);Ok(cue)
    }
    pub fn play_cue(&mut self,id:u8,stereo:Arc<[f32]>,gain:f32)->Result<()>{
        if id>=9||!gain.is_finite()||!(0.0..=1.0).contains(&gain)||stereo.is_empty()||!stereo.len().is_multiple_of(2)||stereo.len()>48_000*2*20{
            return Err(Error::Invalid("Choose a sound up to 20 seconds long.".into()));
        }
        self.cues()?.playback.lock().map_err(|_|Error::Native("Soundboard is busy.".into()))?.start(stereo,gain,id);
        Ok(())
    }
    pub fn stop_cues(&mut self)->Result<()>{
        if !self.cue_input.is_null(){
            let cue=self.cues()?;
            let mut p=cue.playback.lock().map_err(|_|Error::Native("Soundboard is busy.".into()))?;
            p.sounds=Default::default();
        }
        Ok(())
    }
    pub(super) fn close_cues(&mut self){
        if self.cue_input.is_null(){return;}
        unsafe{
            (self.lib.obs_set_output_source)(SLOT,ptr::null_mut());
            (self.lib.obs_source_release)(self.cue_input);
        }
        self.cue_input=ptr::null_mut();
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn plays_once_overlaps_retriggers_and_limiting_is_bounded(){
        let mut v=Voices::default();
        v.start(Arc::from([0.5,-0.5,0.75,-0.75]),1.,0);
        v.start(Arc::from([1.,-1.,0.25,-0.25]),1.,1);
        v.start(Arc::from([0.5,-0.5]),1.,0);
        let mut l=[0.;4];let mut r=[0.;4];
        v.write(&mut l,&mut r);
        assert_eq!(l,[1.,0.25,0.,0.]);assert_eq!(r,[-1.,-0.25,0.,0.]);
        let mut l=[0.;4];let mut r=[0.;4];v.write(&mut l,&mut r);
        assert_eq!(l,[0.;4]);assert_eq!(r,[0.;4]);
    }
}
