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

fn sound_bytes(sound: SoundId) -> &'static [u8] {
    match sound {
        SoundId::Attention => WAV_ATTENTION,
        SoundId::Login => WAV_LOGIN,
        SoundId::Logout => WAV_LOGOUT,
        SoundId::ModAlert => WAV_MODALERT,
        SoundId::NewNote => WAV_NEWNOTE,
        SoundId::Silence => WAV_SILENCE,
        SoundId::Chat => WAV_CHAT,
        SoundId::System => WAV_SYSTEM,
    }
}

pub fn play_sound(sound: SoundId, volume: f32) {
    let bytes = sound_bytes(sound);
    let vol = volume.clamp(0.0, 1.0);
    std::thread::spawn(move || {
        let (_stream, handle) = match rodio::OutputStream::try_default() {
            Ok(out) => out,
            Err(e) => {
                tracing::warn!("Failed to open audio output stream: {e}");
                return;
            }
        };
        let sink = match rodio::Sink::try_new(&handle) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("Failed to create audio sink: {e}");
                return;
            }
        };
        sink.set_volume(vol);
        match rodio::Decoder::new(Cursor::new(bytes)) {
            Ok(src) => {
                sink.append(src);
                sink.sleep_until_end();
            }
            Err(e) => {
                tracing::warn!("Failed to decode sound {sound:?}: {e}");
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
            let mut n = notify_rust::Notification::new();
            n.summary(&title)
                .body(&body)
                .appname("Feather")
                .icon("feather");
            #[cfg(target_os = "linux")]
            {
                n.hint(notify_rust::Hint::DesktopEntry("feather".to_string()));
            }
            let _ = n.show();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_bundled_sounds_decode() {
        let all = [
            SoundId::Attention,
            SoundId::Login,
            SoundId::Logout,
            SoundId::ModAlert,
            SoundId::NewNote,
            SoundId::Silence,
            SoundId::Chat,
            SoundId::System,
        ];
        for sound in all {
            let bytes = sound_bytes(sound);
            rodio::Decoder::new(Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("Bundled sound {sound:?} failed to decode: {e}"));
        }
    }
}
