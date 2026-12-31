//! What is playing, from any app that reports it to Windows.
use crate::state::{self, Media, Picture, Topic};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::Foundation::TimeSpan;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Toggle,
    Next,
    Previous,
}

/// Large enough for the cover in the panel at 200% scaling.
const COVER: u32 = 144;

fn playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Status::Playing)
}

fn cover(s: &Session) -> windows::core::Result<Option<Arc<Picture>>> {
    let stream = s.TryGetMediaPropertiesAsync()?.get()?.Thumbnail()?.OpenReadAsync()?.get()?;
    let size = stream.Size()? as u32;
    if size == 0 || size > 8_000_000 {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(size)?.get()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(crate::image::square(&bytes, COVER).map(Arc::new))
}

fn run(s: &Session, c: Command) -> windows::core::Result<bool> {
    match c {
        Command::Toggle => s.TryTogglePlayPauseAsync(),
        Command::Next => s.TrySkipNextAsync(),
        Command::Previous => s.TrySkipPreviousAsync(),
    }?
    .get()
}

pub fn watch() -> Sender<Command> {
    let (send, commands) = channel();
    super::spawn("media", move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Some(manager) = Manager::RequestAsync().ok().and_then(|r| r.get().ok()) else { return };
        let (mut song, mut art, mut tries) = (String::new(), None, 0);
        loop {
            let command = match commands.recv_timeout(Duration::from_millis(1000)) {
                Err(RecvTimeoutError::Disconnected) => return,
                other => other.ok(),
            };
            let session =
                manager.GetSessions().ok().and_then(|all| all.into_iter().find(playing)).or_else(|| manager.GetCurrentSession().ok());
            let read = session.and_then(|s| {
                if let Some(c) = command {
                    let _ = run(&s, c);
                    std::thread::sleep(Duration::from_millis(120));
                }
                let p = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
                let (title, artist) = (p.Title().ok()?.to_string(), p.Artist().map(|a| a.to_string()).unwrap_or_default());
                if title.is_empty() {
                    return None;
                }
                let now = format!("{title}\u{1}{artist}");
                if now != song {
                    (song, art, tries) = (now, None, 0);
                }
                // Browsers send the picture a moment after the title.
                if art.is_none() && tries < 6 {
                    art = cover(&s).ok().flatten();
                    tries += 1;
                }
                let line = s.GetTimelineProperties().ok();
                let seconds = |t: Option<TimeSpan>| t.map_or(0.0, |t| t.Duration as f64 / 1e7);
                Some(Media {
                    title,
                    artist,
                    playing: playing(&s),
                    art: art.clone(),
                    position: seconds(line.as_ref().and_then(|l| l.Position().ok())),
                    duration: seconds(line.as_ref().and_then(|l| l.EndTime().ok())),
                    // From 1601 to 1970.
                    at: line.and_then(|l| l.LastUpdatedTime().ok()).map_or(0, |t| t.UniversalTime / 10_000 - 11_644_473_600_000),
                })
            });
            if read.is_none() {
                (song, art) = (String::new(), None);
            }
            state::put(Topic::Media, read, |s| &mut s.media);
        }
    });
    send
}
