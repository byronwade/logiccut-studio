//! External help opens in the system browser. Renderers select a resource
//! by name and never pass arbitrary files or shell commands.
#[cfg(windows)]
pub(super) fn browser(url:&str)->Result<(),String>{
    use std::ptr::null;
    #[link(name="shell32")]
    extern "system" {
        fn ShellExecuteW(hwnd:*mut std::ffi::c_void,op:*const u16,file:*const u16,params:*const u16,dir:*const u16,show:i32)->isize;
    }
    if !url.starts_with("https://") || url.chars().any(char::is_control){return Err("Invalid browser link.".into());}
    let url:Vec<_>=url.encode_utf16().chain(Some(0)).collect();
    let result=unsafe{ShellExecuteW(std::ptr::null_mut(),null(),url.as_ptr(),null(),null(),1)};
    if result>32{Ok(())}else{Err("Couldn't open the default browser.".into())}
}
#[cfg(not(windows))]
pub(super) fn browser(_: &str)->Result<(),String>{Err("Open this link on Windows.".into())}

#[tauri::command]
pub fn studio_resource(id:String)->Result<(),String>{
    let url=match id.as_str(){
        "discord-streamer"=>"https://support.discord.com/hc/en-us/articles/218485407-Streamer-Mode-101",
        "discord-overlay"=>"https://support.discord.com/hc/en-us/articles/223415707-Using-Discord-s-OBS-Streamkit-Overlay",
        "discord-webhook"=>"https://support.discord.com/hc/en-us/articles/228383668-Intro-to-Webhooks",
        "twitch-console"=>"https://dev.twitch.tv/console/apps",
        "twitch-dashboard"=>"https://dashboard.twitch.tv/",
        "twitch-rules"=>"https://www.twitch.tv/p/en/legal/terms-of-service/",
        "kick-console"=>"https://kick.com/settings/developer",
        "kick-dashboard"=>"https://dashboard.kick.com/",
        "kick-rules"=>"https://help.kick.com/en/articles/11091744-multistreaming-and-the-kick-partner-program",
        "kick-events"=>"https://docs.kick.com/events/webhook-security",
        "youtube-console"=>"https://console.cloud.google.com/apis/credentials",
        "youtube-dashboard"=>"https://studio.youtube.com/",
        "youtube-terms"=>"https://www.youtube.com/t/terms",
        "google-privacy"=>"https://policies.google.com/privacy",
        "google-remove"=>"https://myaccount.google.com/permissions",
        "discord"=>"https://discord.com/channels/@me",
        _=>return Err("Unknown Studio resource.".into())
    };
    browser(url)
}
