//! Stinger playback is opt-in. A project stores pad assignments and gain.
//! Only decoded samples and an opaque session handle enter the callback.
use super::*;
use std::time::Duration;

const RATE:usize=48_000;
const LIMIT:usize=20*RATE*2;
#[derive(Clone)]
struct Sample{id:String,pcm:Arc<[f32]>}
#[derive(Default,Clone)]
pub struct Bank{
    slots:Arc<Mutex<[Option<Sample>;9]>>,
    decode:Arc<Mutex<()>>,
}
fn synth(id:&str)->StudioResult<Vec<f32>>{
    use std::f32::consts::TAU;
    let (len,tones):(_, &[(f32,f32,f32)])=match id{
        "signal"=>(1.05,&[(0.,523.25,0.22),(0.085,783.99,0.21),(0.17,1046.5,0.20)]),
        "button"=>(0.48,&[(0.,246.94,0.35),(0.04,739.99,0.18)]),
        "drop"=>(1.45,&[(0.,146.83,0.3),(0.16,110.,0.23),(0.39,73.42,0.36)]),
        "clear"=>(1.55,&[(0.,440.,0.25),(0.08,554.36,0.20),(0.16,659.25,0.18),(0.3,880.,0.12)]),
        _=>return Err("Choose a sound cue.".into())
    };
    let mut data=Vec::with_capacity(2*(len*RATE as f32) as usize);
    for i in 0..(len*RATE as f32)as usize{
        let t=i as f32/RATE as f32;
        let mut lr=[0f32;2];
        for (j,&(when,hz,amp)) in tones.iter().enumerate(){
            let a=t-when;if a<0.{continue;}
            let env=(a/0.006).min(1.)*(-5.*a/len).exp()*((len-t)*30.).min(1.);
            let phase=TAU*a*hz;
            let v=(phase.sin()+0.27*(2.*phase).sin()+0.1*(3.*phase).sin())*env*amp;
            lr[j%2]+=v;lr[1-j%2]+=v*0.86;
        }
        data.extend_from_slice(&lr);
    }
    Ok(data)
}
fn decode(file:String)->StudioResult<Vec<f32>>{
    security::validate_paths(&json!({"file":file}),&application_root()?)?;
    let mut proc=std::process::Command::new(crate::programs::find("ffmpeg"));
    proc.args(["-nostdin","-v","error","-threads","1","-filter_threads","1","-protocol_whitelist","file,pipe","-i"])
        .arg(file).args(["-t","20.01","-vn","-dn","-sn","-map","0:a:0","-ar","48000","-ac","2","-f","f32le","pipe:1"]);
    let bytes=ai_chat::bounded_output(proc,String::new(),Duration::from_secs(18),LIMIT*4+8)
        .map_err(|_|"Unable to read this audio. Choose a clip with sound and check FFmpeg.")?;
    if bytes.len()>LIMIT*4{return Err("Trim this sound to 20 seconds or less in Edit.".into());}
    if bytes.len()<80||bytes.len()%8!=0{return Err("This clip has no usable audio.".into());}
    let mut pcm:Vec<_>=bytes.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
    let len=pcm.len();
    for (n,v) in pcm.iter_mut().enumerate(){
        if !v.is_finite(){return Err("This sound has invalid samples.".into());}
        *v=v.clamp(-1.,1.)*(n.min(len-1-n) as f32/240.).min(1.);
    }
    Ok(pcm)
}

impl Bank{
    fn clear(&self)->StudioResult<()>{
        *self.slots.lock().map_err(|_|"The soundboard is unavailable.")?=Default::default();
        Ok(())
    }
    fn load(&self,index:usize,args:Value)->StudioResult<Value>{
        let _guard=self.decode.lock().map_err(|_|"Wait for the last cue to load.")?;
        let pcm=if let Some(file)=args["file"].as_str(){decode(file.into())?}
            else{synth(args["sound"].as_str().unwrap_or(""))?};
        let id=uuid::Uuid::new_v4().to_string();
        let duration_ms=pcm.len()*1000/(RATE*2);
        let mut slots=self.slots.lock().map_err(|_|"The soundboard is unavailable.")?;
        slots[index]=Some(Sample{id:id.clone(),pcm:pcm.into()});
        Ok(json!({"id":id,"duration":duration_ms}))
    }
    fn command(&self,studio:&StudioState,action:&str,args:Value)->StudioResult<Value>{
        let slot=args["slot"].as_u64().filter(|&n|n<9).map(|n|n as usize);
        let sample=match action{
            "load"=>return self.load(slot.ok_or("Choose a pad.")?,args),
            "play"=>{
                let n=slot.ok_or("Choose a pad.")?;
                let gain=args["db"].as_f64().filter(|v|(-50.0..=0.0).contains(v)).ok_or("Choose a volume up to 0 dB.")?;
                let data=self.slots.lock().map_err(|_|"The soundboard is unavailable.")?[n].clone()
                    .filter(|c|args["id"]==c.id).ok_or("Load this sound again.")?;
                Some((n as u8,data.pcm,10.0f32.powf(gain as f32/20.0)))
            }
            "stop"=>None,
            "clear"=>{self.clear()?;None},
            _=>return Err("Unknown soundboard action.".into()),
        };
        studio.execute(move|i|match i.server.controller.backend_mut(){
            Backend::Native(b)=>{
                if let Some((n,pcm,gain))=sample{b.play_cue(n,pcm,gain)}else{b.stop_cues()}.map_err(|e|e.to_string())?;
                Ok(json!({"simulated":false}))
            },
            Backend::Mock(_)=>Ok(json!({"simulated":true}))
        })
    }
}
#[tauri::command]
pub async fn studio_sound(window:tauri::Window,bank:tauri::State<'_,Bank>,studio:tauri::State<'_,StudioState>,action:String,args:Value)->StudioResult<Value>{
    if window.label()!="main"{return Err("Use the soundboard from the main window.".into());}
    let studio=studio.inner().clone();let bank=bank.inner().clone();
    tauri::async_runtime::spawn_blocking(move||bank.command(&studio,&action,args)).await.map_err(|e|e.to_string())?
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn default_cues_are_audible_bounded_stereo(){
        for name in ["clear","button","signal","drop"]{
            let v=synth(name).unwrap();
            assert_eq!(v.len()%2,0);assert!(!v.is_empty()&&v.len()<LIMIT);
            assert!(v.iter().all(|n|n.abs()<1.));
            assert!(v.iter().any(|n|n.abs()>0.1));
        }
    }
}
