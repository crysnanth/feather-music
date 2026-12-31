//! Teclas de mídia do teclado e painel de mídia do Windows.
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, Ref, Result, factory};

pub enum Key {
    Play,
    Pause,
    Next,
    Previous,
}

pub struct Media(SystemMediaTransportControls);

impl Media {
    /// `press` roda em uma thread do Windows.
    pub fn new(window: isize, press: impl Fn(Key) + Send + 'static) -> Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(window as *mut _))? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.ButtonPressed(&TypedEventHandler::new(move |_, event: Ref<Pressed>| {
            let key = match event.ok()?.Button()? {
                Button::Play => Key::Play,
                Button::Pause => Key::Pause,
                Button::Next => Key::Next,
                Button::Previous => Key::Previous,
                _ => return Ok(()),
            };
            press(key);
            Ok(())
        }))?;
        controls.SetIsEnabled(false)?;
        Ok(Self(controls))
    }

    pub fn status(&self, live: bool, playing: bool) -> Result<()> {
        self.0.SetIsEnabled(live)?;
        self.0.SetIsNextEnabled(live)?;
        self.0.SetIsPreviousEnabled(live)?;
        self.0.SetPlaybackStatus(if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })
    }

    pub fn song(&self, name: &str, artists: &str, cover: Option<&str>) -> Result<()> {
        let display = self.0.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(name))?;
        music.SetArtist(&HSTRING::from(artists))?;
        if let Some(url) = cover {
            let uri = Uri::CreateUri(&HSTRING::from(url))?;
            display.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&uri)?)?;
        }
        display.Update()
    }
}
