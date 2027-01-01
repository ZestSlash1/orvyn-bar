//! The card that a downloaded copy opens with: one press installs the bar, another only tries it.
use crate::act::{Act, Setup};
use crate::app::look_at_effects;
use crate::bar::{orb_ball, orb_eyes, Id, Panel};
use crate::config::{Light, Material};
use crate::draw::{Gfx, Ink, Rect, Style};
use crate::forms::switch;
use crate::page::{Builder, Page, BODY};
use crate::setup;
use crate::sheet::{Open, Sheet};
use crate::theme::{self, Theme, TEXT};
use crate::window::{self, Display, Kind, Waiter, WM_CHANGED};
use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::Instant;
use windows::core::{h, Result};
use windows::Win32::Foundation::{LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WIDTH: f32 = 372.0;
/// Room around the card for its light and its shadow.
const AROUND: f32 = 46.0;
const HEIGHT: f32 = 400.0;
const BEAT: u32 = 33;

/// What the person chose.
pub enum Choice {
    Nothing,
    /// Run this copy as it is.
    Try,
    /// The installed bar, ready to start.
    Installed(PathBuf),
}

#[derive(Clone, PartialEq, Debug)]
enum Step {
    Offer,
    Working,
    Failed(String),
}

/// Compares versions such as 1.10.0 and 1.9.2 by their numbers.
fn compare(a: &str, b: &str) -> Ordering {
    let parts = |v: &str| v.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<u32>>();
    parts(a).cmp(&parts(b))
}

/// What the card says, and what its button is called, given the version that is installed already.
fn offer(installed: Option<&str>, own: &str) -> (String, &'static str) {
    let Some(old) = installed else {
        return ("Your apps, music, servers and clock in one quiet bar at the top of the screen.".into(), "Install");
    };
    match compare(old, own) {
        Ordering::Less => (format!("Version {old} is on this PC. This is {own}.\nYour settings stay as they are."), "Update"),
        Ordering::Equal => (format!("Version {own} is on this PC already.\nYour settings stay as they are."), "Install Again"),
        Ordering::Greater => (format!("Version {old} is on this PC.\nThis one is older: {own}."), "Install Anyway"),
    }
}

struct Card {
    g: Gfx,
    sheet: Sheet,
    theme: Theme,
    k: f32,
    installed: Option<String>,
    /// A bar is running, so there is nothing to try.
    running: bool,
    at_login: bool,
    step: Step,
    /// The install that is under way.
    work: Option<Receiver<std::io::Result<PathBuf>>>,
    choice: Option<Choice>,
    /// The keys chose what is selected, not the pointer.
    by_keys: bool,
    /// Only to be looked at.
    show: bool,
}

/// Text in the middle of the card, over two lines if it needs them.
fn centred(b: &mut Builder, text: &str, style: Style, tall: f32, ink: Ink) {
    for t in b.g.two_lines(text, style, b.inner() - 8.0) {
        let (x, y) = ((b.w - t.w) / 2.0, b.y + tall / 2.0);
        b.draw(move |p| p.text(&t, x, y, ink));
        b.y += tall;
    }
}

impl Card {
    fn page(&self) -> Page {
        let mut b = Builder::panel(&self.g, self.theme, WIDTH);
        let (orb, soft, dim) = (64.0, self.theme.soft(), self.theme.dim());
        let x = (WIDTH - orb) / 2.0;
        b.draw(move |p| {
            orb_ball(p, x, 24.0, orb, None);
            p.at(x, 24.0, |p| orb_eyes(p, orb));
        });
        b.y = 102.0;
        centred(&mut b, "Orvyn Bar", Style::new(190, 640), 28.0, TEXT);
        b.y += 2.0;
        let (says, press) = offer(self.installed.as_deref(), env!("CARGO_PKG_VERSION"));
        match &self.step {
            Step::Failed(why) => centred(&mut b, why, BODY, 19.0, theme::BAD),
            _ => says.lines().for_each(|line| centred(&mut b, line, BODY, 19.0, soft)),
        }
        b.y += 12.0;
        switch(&mut b, "Start with Windows", "The bar is there when you sign in", self.at_login, Act::OpenAtLogin);
        b.y += 10.0;

        let r = Rect::new(b.pad, b.y, b.inner(), 36.0);
        let (label, ink) = match self.step {
            Step::Offer => (press, TEXT),
            Step::Failed(_) => ("Try Again", TEXT),
            Step::Working => ("Installing…", TEXT.dim(0.55)),
        };
        // White hides the plate that the sheet puts behind what is chosen, so this button shows it by itself.
        let by_keys = self.by_keys;
        let chosen = self.sheet.selected().and_then(|i| self.sheet.act(i)) == Some(Act::Setup(Setup::Install));
        b.draw(move |p| {
            if chosen && by_keys {
                p.edge(r.inset(-3.0), 14.0, 2.0, theme::BLUE);
            }
            p.fill(r, 11.0, if chosen { Ink::WHITE } else { ink.dim(0.94) });
        });
        if self.step != Step::Working {
            b.hit(r, 11.0, Act::Setup(Setup::Install));
        }
        let t = self.g.text(label, Style::new(135, 600), r.w);
        b.draw(move |p| p.text(&t, r.x + (r.w - t.w) / 2.0, r.middle(), Ink::hex(0x0B0C10)));
        b.y += 44.0;
        let r = Rect::new(b.pad, b.y, b.inner(), 32.0);
        b.button(r, 11.0, Act::Setup(Setup::Leave));
        let t = self.g.text(if self.running { "Not Now" } else { "Just Try It" }, Style::new(130, 500), r.w);
        b.draw(move |p| p.text(&t, r.x + (r.w - t.w) / 2.0, r.middle(), TEXT));
        b.y += 40.0;
        centred(&mut b, "Only for you, without administrator rights.", Style::new(115, 440), 18.0, dim);
        b.y += 12.0;
        b.finish()
    }

    fn perform(&mut self, act: Act) -> Result<()> {
        match act {
            Act::OpenAtLogin => self.at_login = !self.at_login,
            Act::Setup(Setup::Install) if self.step != Step::Working => {
                self.step = Step::Working;
                let (done, work) = channel();
                let (login, show, card) = (self.at_login, self.show, self.sheet.hwnd.0 as isize);
                // Ending the old bar and copying the file take a moment, and the card should not freeze meanwhile.
                std::thread::spawn(move || {
                    let made = if show { Err(std::io::Error::other("only a picture")) } else { setup::install(login) };
                    let _ = done.send(made);
                    unsafe {
                        let _ = PostMessageW(Some(crate::apps::h(card)), WM_CHANGED, WPARAM(0), LPARAM(0));
                    }
                });
                self.work = Some(work);
            }
            Act::Setup(Setup::Leave) => self.choice = Some(if self.running { Choice::Nothing } else { Choice::Try }),
            _ => {}
        }
        self.sheet.update(&self.g, self.theme, self.page())
    }

    fn step(&mut self, by: isize) -> Result<()> {
        self.by_keys = true;
        self.sheet.step(&self.g, by)?;
        self.sheet.update(&self.g, self.theme, self.page())
    }

    fn point(&mut self, hit: Option<usize>) -> Result<()> {
        if hit == self.sheet.selected() {
            return Ok(());
        }
        self.by_keys = false;
        self.sheet.select(&self.g, hit)?;
        self.sheet.update(&self.g, self.theme, self.page())
    }

    fn handle(&mut self, m: window::Message) -> Result<()> {
        let place = || ((m.at().0 as f32) / self.k, (m.at().1 as f32) / self.k);
        match m.what {
            WM_CLOSE => self.choice = Some(Choice::Nothing),
            WM_CHANGED => match self.work.take().and_then(|w| w.try_recv().ok()) {
                Some(Ok(exe)) => self.choice = Some(Choice::Installed(exe)),
                Some(Err(e)) => {
                    self.step = Step::Failed(format!("That did not work: {e}"));
                    return self.sheet.update(&self.g, self.theme, self.page());
                }
                None => {}
            },
            WM_MOUSEMOVE => {
                let (x, y) = place();
                unsafe {
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: m.hwnd,
                        dwHoverTime: 0,
                    });
                }
                return self.point(self.sheet.hit(x, y));
            }
            WM_MOUSELEAVE => return self.point(None),
            WM_LBUTTONDOWN => {
                let (x, y) = place();
                if self.sheet.hit(x, y).is_some() {
                    return self.sheet.pressed(true);
                }
                // Everywhere else the card can be moved by.
                if self.sheet.covers(x, y) {
                    unsafe {
                        let _ = ReleaseCapture();
                        SendMessageW(m.hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                    }
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = place();
                self.sheet.pressed(false)?;
                if let Some(act) = self.sheet.hit(x, y).and_then(|i| self.sheet.act(i)) {
                    return self.perform(act);
                }
            }
            WM_KEYDOWN => match VIRTUAL_KEY(m.w.0 as u16) {
                VK_ESCAPE if self.step != Step::Working => self.choice = Some(Choice::Nothing),
                VK_TAB => return self.step(if m.held.shift { -1 } else { 1 }),
                VK_DOWN => return self.step(1),
                VK_UP => return self.step(-1),
                VK_RETURN | VK_SPACE => {
                    // The pointer may rest on something by chance, where the file was opened. That does not count.
                    let chosen = self.sheet.selected().filter(|_| self.by_keys).and_then(|i| self.sheet.act(i));
                    return self.perform(chosen.unwrap_or(Act::Setup(Setup::Install)));
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}

/// The display that the pointer is on, where a person just clicked.
fn display() -> Option<Display> {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    let all = window::displays();
    let here = |d: &&Display| (d.screen.left..d.screen.right).contains(&p.x) && (d.screen.top..d.screen.bottom).contains(&p.y);
    all.iter().find(here).or(all.first()).copied()
}

/// Shows the card until the person has chosen. `at` puts it somewhere else, only to be looked at.
pub fn ask(running: bool, at: Option<Display>) -> Result<Choice> {
    let Some(d) = at.or_else(display) else { return Ok(Choice::Try) };
    let g = Gfx::new()?;
    let (glass, moves) = look_at_effects();
    g.still.set(!moves);
    let theme = Theme { material: if glass { Material::Frosted } else { Material::Obsidian }, light: Light::Full, dark_text: false };
    let (w, h) = (((WIDTH + 2.0 * AROUND) * d.k) as i32, ((HEIGHT + 2.0 * AROUND) * d.k) as i32);
    let (x, y) = ((d.screen.left + d.screen.right - w) / 2, (d.screen.top + d.screen.bottom - h) / 2);
    let hwnd = window::create(Kind::Card, "Orvyn Bar Setup", RECT { left: x, top: y, right: x + w, bottom: y + h })?;
    let mut sheet = Sheet::new(&g, hwnd)?;
    sheet.gap = AROUND;
    let installed = setup::installed();
    let at_login = installed.is_none() || setup::opens_at_login();
    let mut card = Card {
        g,
        sheet,
        theme,
        k: d.k,
        installed,
        running,
        at_login,
        step: Step::Offer,
        work: None,
        choice: None,
        by_keys: false,
        show: at.is_some(),
    };
    let page = card.page();
    let open = Open { panel: Panel::Settings, from: Id::Panel(Panel::Settings), display: 0, anchor: (0.0, WIDTH + 2.0 * AROUND) };
    card.sheet.show(&card.g, theme, d.k, open, page, (WIDTH + 2.0 * AROUND, HEIGHT))?;
    unsafe {
        let _ = ShowWindow(hwnd, if at.is_some() { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if at.is_none() {
            let _ = SetForegroundWindow(hwnd);
        }
    }
    let (waiter, mut beat, mut t) = (Waiter::new()?, Instant::now(), 0.0);
    let choice = loop {
        Waiter::dispatch();
        for m in window::take_messages() {
            card.handle(m)?;
        }
        if let Some(choice) = card.choice.take() {
            break choice;
        }
        let leaving = card.g.tidy();
        let lit = card.sheet.is_lit() && !card.g.still.get();
        if waiter.wait(lit.then_some(BEAT), if leaving { 60 } else { u32::MAX }) {
            t += beat.elapsed().as_secs_f32().min(0.1);
            beat = Instant::now();
            let _ = card.g.clock.InsertScalar(h!("t"), t);
        }
    };
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    Ok(choice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_says_what_it_will_do() {
        for (installed, button) in
            [(None, "Install"), (Some("1.2.0"), "Update"), (Some("1.3.0"), "Install Again"), (Some("1.10.0"), "Install Anyway")]
        {
            assert_eq!(offer(installed, "1.3.0").1, button, "{installed:?}");
        }
    }
}
