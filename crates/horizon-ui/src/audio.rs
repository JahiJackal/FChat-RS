use fchat_core::{NotificationEvent, SoundId};
use fchat_storage::GeneralSettings;
use std::io::Cursor;

static WAV_ATTENTION: &[u8] = include_bytes!("../assets/sounds/attention.wav");
static WAV_LOGIN: &[u8] = include_bytes!("../assets/sounds/login.wav");
static WAV_LOGOUT: &[u8] = include_bytes!("../assets/sounds/logout.wav");
static WAV_MODALERT: &[u8] = include_bytes!("../assets/sounds/modalert.wav");
static WAV_NEWNOTE: &[u8] = include_bytes!("../assets/sounds/newnote.wav");
static WAV_SILENCE: &[u8] = include_bytes!("../assets/sounds/silence.wav");
static WAV_CHAT: &[u8] = include_bytes!("../assets/sounds/chat.wav");
static WAV_SYSTEM: &[u8] = include_bytes!("../assets/sounds/system.wav");

pub fn play_sound(sound: SoundId, volume: f32) {
    let bytes: &'static [u8] = match sound {
        SoundId::Attention => WAV_ATTENTION,
        SoundId::Login => WAV_LOGIN,
        SoundId::Logout => WAV_LOGOUT,
        SoundId::ModAlert => WAV_MODALERT,
        SoundId::NewNote => WAV_NEWNOTE,
        SoundId::Silence => WAV_SILENCE,
        SoundId::Chat => WAV_CHAT,
        SoundId::System => WAV_SYSTEM,
    };
    let vol = volume.clamp(0.0, 1.0);
    std::thread::spawn(move || {
        if let Ok((_stream, handle)) = rodio::OutputStream::try_default() {
            if let Ok(sink) = rodio::Sink::try_new(&handle) {
                sink.set_volume(vol);
                if let Ok(src) = rodio::Decoder::new(Cursor::new(bytes)) {
                    sink.append(src);
                    sink.sleep_until_end();
                }
            }
        }
    });
}

pub fn dispatch_notification(evt: &NotificationEvent, general: &GeneralSettings) {
    if general.play_sound {
        play_sound(evt.sound, general.sound_volume);
    }
    if general.desktop_notifications {
        let title = format!("{} — {}", evt.character_name, evt.title);
        let body = evt.body.clone();
        std::thread::spawn(move || {
            let _ = notify_rust::Notification::new()
                .summary(&title)
                .body(&body)
                .appname("F-Chat RS")
                .show();
        });
    }
}
