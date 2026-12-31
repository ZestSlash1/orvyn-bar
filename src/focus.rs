//! What earns the pill in the middle of the bar. Only one thing at a time gets the light.
use crate::state::State;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    /// Something that was up is down.
    Trouble,
    /// Claude is working.
    Agent,
    Media,
}

impl Focus {
    /// Music is pleasant, not urgent, so it shows without the light.
    pub fn is_lit(self) -> bool {
        self != Focus::Media
    }
}

/// What goes in the pill, and what waits in the small circle beside it.
pub fn choose(s: &State) -> (Option<Focus>, Option<Focus>) {
    let playing = s.media.as_ref().map(|m| m.playing);
    let trouble = !s.trouble().is_empty();
    let mut order = [(Focus::Trouble, trouble), (Focus::Agent, s.working() > 0), (Focus::Media, playing == Some(true))]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(f, _)| f);
    let first = order.next();
    // Paused music keeps its place in the circle, but never takes the pill.
    let second = order.next().or(playing.filter(|_| first.is_some() && first != Some(Focus::Media)).map(|_| Focus::Media));
    (first, second)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Agent, Media, Server};

    #[test]
    fn trouble_first_then_claude_then_music() {
        let mut s = State::default();
        assert_eq!(choose(&s), (None, None));
        s.media = Some(Media { playing: false, ..Default::default() });
        assert_eq!(choose(&s), (None, None));
        s.media = Some(Media { playing: true, ..Default::default() });
        assert_eq!(choose(&s), (Some(Focus::Media), None));
        s.agents = vec![Agent { title: "x".into(), working: true, age: 0 }];
        assert_eq!(choose(&s), (Some(Focus::Agent), Some(Focus::Media)));
        s.servers = vec![Server { name: "x".into(), url: String::new(), ms: None, up: Some(false) }];
        assert_eq!(choose(&s), (Some(Focus::Trouble), Some(Focus::Agent)));
    }
}
