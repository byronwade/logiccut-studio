//! Optional shortcuts while the game or call owns focus. Register only the
//! exact chords chosen in Studio. No hooks or raw keyboard event capture.
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::Mutex;

#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding{ pub action:String, pub key:String }
fn parse(bindings:&[Binding])->Result<Vec<(u32,u32)>,String>{
    let mut actions=HashSet::new();
    let mut chords=HashSet::new();
    let mut out=Vec::new();
    for b in bindings{
        let action=&b.action;
        if !matches!(action.as_str(),"break"|"silence"|"mute-call"|"mute-mic"|"clip"|"mark"|"next"|"back"|"take"|"pads-stop")
            &&!(1..=9).any(|n|*action==format!("shot-{n}")||*action==format!("pad-{n}")){
            return Err("Choose a supported show control.".into());
        }
        if !actions.insert(action){return Err("Each control has one global shortcut.".into());}
        let mut modifiers=0u32;
        let mut key=0u32;
        for part in b.key.split('+'){
            let mask=match part{
                "Ctrl"=>2,"Alt"=>1,"Shift"=>4,
                _=>{
                    if key!=0{return Err("Choose a single key after the modifiers.".into());}
                    key=match part{
                        s if s.len()==1&&s.as_bytes()[0].is_ascii_alphanumeric()=>s.as_bytes()[0].to_ascii_uppercase() as u32,
                        s if s.starts_with('F')=>s[1..].parse::<u32>().ok().filter(|n|(1..=24).contains(n)&&*n!=12).map(|n|111+n)
                          .ok_or("Use a function key other than F12.")?,
                        _=>return Err("Use a letter, a number or a function key.".into())
                    };
                    continue;
                }
            };
            if modifiers&mask!=0||key!=0{return Err("Use each modifier once, before the key.".into());}
            modifiers|=mask;
        }
        if key==0||modifiers&3==0{return Err("Include Ctrl or Alt with a shortcut key.".into());}
        if key==115&&modifiers&1!=0{return Err("Alt+F4 is reserved for closing windows.".into());}
        if !chords.insert((modifiers,key)){return Err(format!("{} is already assigned.",b.key));}
        out.push((modifiers,key));
    }
    Ok(out)
}
#[derive(Default)]
pub struct Keys(Mutex<Option<Active>>);
#[cfg(windows)]
struct Active{thread_id:u32,thread:Option<std::thread::JoinHandle<()>>}
#[cfg(not(windows))]
struct Active;
#[cfg(windows)]
impl Drop for Active{
    fn drop(&mut self){
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW,WM_QUIT};
        let sent=unsafe{PostThreadMessageW(self.thread_id,WM_QUIT,0,0)};
        if sent!=0{if let Some(thread)=self.thread.take(){let _=thread.join();}}
    }
}
#[cfg(windows)]
fn begin(bindings:Vec<Binding>,emit:impl Fn(&str)+Send+'static)->Result<Active,String>{
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::{Input::KeyboardAndMouse::{RegisterHotKey,UnregisterHotKey,MOD_NOREPEAT},
        WindowsAndMessaging::{PeekMessageW,GetMessageW,MSG,PM_NOREMOVE,WM_HOTKEY}}};
    let keys=parse(&bindings)?;
    let (tx,rx)=std::sync::mpsc::sync_channel(1);
    let thread=std::thread::Builder::new().name("studio-shortcuts".into()).spawn(move||{
        let mut msg:MSG=unsafe{std::mem::zeroed()};
        let null=std::ptr::null_mut();
        unsafe{PeekMessageW(&mut msg,null,0,0,PM_NOREMOVE);}
        let mut registered=0;
        let mut result=Ok(unsafe{GetCurrentThreadId()});
        for (i,(mods,key)) in keys.into_iter().enumerate(){
            if unsafe{RegisterHotKey(null,100+i as i32,mods|MOD_NOREPEAT,key)}==0{
                result=Err(format!("{} is unavailable. Choose another shortcut.",bindings[i].key));break;
            }
            registered+=1;
        }
        if result.is_ok()&&tx.send(result.clone()).is_ok(){
            while unsafe{GetMessageW(&mut msg,null,0,0)}>0{
                if msg.message==WM_HOTKEY{
                    if let Some(b)=bindings.get(msg.wParam.wrapping_sub(100)){emit(&b.action);}
                }
            }
        }
        for i in 0..registered{unsafe{UnregisterHotKey(null,100+i);}}
        if result.is_err(){let _=tx.send(result);}
    }).map_err(|e|e.to_string())?;
    let thread_id=rx.recv_timeout(std::time::Duration::from_secs(3)).map_err(|_|"Could not start global shortcuts.")??;
    Ok(Active{thread_id,thread:Some(thread)})
}
#[tauri::command]
pub fn studio_hotkeys(window:tauri::Window,keys:tauri::State<'_,Keys>,bindings:Vec<Binding>)->Result<(),String>{
    if window.label()!="main"{return Err("Set shortcuts in the main window.".into());}
    parse(&bindings)?;
    let mut slot=keys.0.lock().map_err(|_|"Shortcut settings are unavailable.")?;
    slot.take();
    if bindings.is_empty(){return Ok(());}
    #[cfg(windows)]
    {
        use tauri::{Emitter,Manager};
        let handle=window.app_handle().clone();
        *slot=Some(begin(bindings,move|action|{let _=handle.emit_to("main","studio-hotkey",action);})?);
        Ok(())
    }
    #[cfg(not(windows))]
    {Err("Global keys require Windows.".into())}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn entry(action:&str,key:&str)->Binding{Binding{action:action.into(),key:key.into()}}
    #[test]
    fn only_specific_modified_show_controls_can_be_registered(){
        assert_eq!(parse(&[entry("shot-1","Ctrl+Shift+1"),entry("pad-8","Alt+F8")]).unwrap(),vec![(6,49),(1,119)]);
        for bad in ["A","Shift+B","Alt+F4","Ctrl+F12","Ctrl+Ctrl+3","Ctrl+K+9","Ctrl+Enter","Ctrl+F25"]{
            assert!(parse(&[entry("mute-call",bad)]).is_err(),"{bad}");
        }
        assert!(parse(&[entry("start-broadcast","Alt+L")]).is_err());
        assert!(parse(&[entry("next","Ctrl+Shift+Z"),entry("back","Shift+Ctrl+z")]).is_err());
    }
}
