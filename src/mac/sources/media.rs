//! What is playing in Spotify and Apple Music. Both tell every app that listens when a song starts or stops, so
//! nothing has to be asked for, and the person is not bothered with a permission before they press a button.
use crate::state::{self, Media, Topic};
use block2::RcBlock;
use objc2_foundation::*;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Toggle,
    Next,
    Previous,
}

/// The player that spoke last: the name scripts know it by, and its identifier.
static PLAYER: Mutex<Option<(&str, &str)>> = Mutex::new(None);

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn news(player: (&'static str, &'static str), info: &NSDictionary) {
    let text = |key: &str| info.objectForKey(&NSString::from_str(key))?.downcast::<NSString>().ok().map(|s| s.to_string());
    let number = |key: &str| info.objectForKey(&NSString::from_str(key))?.downcast::<NSNumber>().ok().map(|n| n.as_f64());
    let says = text("Player State").unwrap_or_default();
    let title = text("Name").unwrap_or_default();
    if says == "Stopped" || title.is_empty() {
        return gone(player.1);
    }
    let playing = says == "Playing";
    *PLAYER.lock().unwrap_or_else(|e| e.into_inner()) = Some(player);
    // Spotify says where in the song it is. Apple Music does not, so there is no line to show for it.
    let position = number("Playback Position");
    let duration = if position.is_some() { number("Duration").unwrap_or(0.0) / 1000.0 } else { 0.0 };
    let song = Media {
        title,
        artist: text("Artist").unwrap_or_default(),
        playing,
        art: None,
        position: position.unwrap_or(0.0),
        duration,
        at: now(),
    };
    state::put(Topic::Media, Some(song), |s| &mut s.media);
}

/// The player ended, which not every one of them announces.
pub fn gone(id: &str) {
    let mut player = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if player.is_some_and(|p| p.1 == id) {
        *player = None;
        drop(player);
        state::put(Topic::Media, None, |s| &mut s.media);
    }
}

/// The identifier of the player that is shown.
pub fn player() -> Option<&'static str> {
    PLAYER.lock().unwrap_or_else(|e| e.into_inner()).map(|p| p.1)
}

pub fn watch() {
    let center = NSDistributedNotificationCenter::defaultCenter();
    let all = [
        ("com.spotify.client.PlaybackStateChanged", ("Spotify", "com.spotify.client")),
        ("com.apple.Music.playerInfo", ("Music", "com.apple.music")),
    ];
    for (name, player) in all {
        let heard = RcBlock::new(move |n: NonNull<NSNotification>| {
            if let Some(info) = unsafe { n.as_ref() }.userInfo() {
                news(player, &info);
            }
        });
        let queue = NSOperationQueue::mainQueue();
        let name = NSString::from_str(name);
        let kept = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&name), None, Some(&queue), &heard) };
        std::mem::forget(kept);
    }
}

pub fn run(c: Command) {
    let Some((name, _)) = *PLAYER.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let does = match c {
        Command::Toggle => "playpause",
        Command::Next => "next track",
        Command::Previous => "previous track",
    };
    crate::apps::ask(&format!("tell application \"{name}\" to {does}"));
}
