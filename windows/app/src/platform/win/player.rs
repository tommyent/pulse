//! One playing sound. Windows' media player reads every format the PC has a decoder for, and several can play at once.

use windows::Media::{
    Core::MediaSource,
    Playback::{MediaPlaybackState, MediaPlayer, MediaPlayerAudioCategory},
};
use windows::core::HSTRING;

pub struct Player(MediaPlayer);

impl Player {
    pub fn start(uri: &str, repeat: bool) -> Option<Self> {
        let start = || {
            let player = Self(MediaPlayer::new()?);
            // An alert isn't music: keep it off the volume flyout and away from the media keys.
            player.0.CommandManager()?.SetIsEnabled(false)?;
            player.0.SetAudioCategory(MediaPlayerAudioCategory::Alerts)?;
            player.0.SetIsLoopingEnabled(repeat)?;
            let uri = windows::Foundation::Uri::CreateUri(&HSTRING::from(uri))?;
            player.0.SetSource(&MediaSource::CreateFromUri(&uri)?)?;
            player.0.Play()?;
            windows::core::Result::Ok(player)
        };
        start().ok()
    }

    pub fn is_playing(&self) -> bool {
        self.0
            .PlaybackSession()
            .and_then(|session| session.PlaybackState())
            .is_ok_and(|state| [MediaPlaybackState::Opening, MediaPlaybackState::Playing].contains(&state))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
