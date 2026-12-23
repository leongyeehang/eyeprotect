//! The break itself. Runs in its own short-lived process, so its memory is only
//! used while a break is showing.
pub mod backdrop;
pub mod blink;
pub mod blur;
pub mod draw;
pub mod fade;
pub mod model;
pub mod text;

use crate::{cli::exit_code, platform::BreakArgs};
use blur::Image;
use draw::{ButtonId, Part, View};
use eyeprotect_core::{engine::Outcome, settings::BreakStyle};
use model::{Input, Model};
use std::{
    num::NonZeroU32,
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};
use text::Fonts;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId, WindowLevel},
};

type Error = Box<dyn std::error::Error>;

const FRAME: Duration = Duration::from_millis(16);
const BLINK_FRAME: Duration = Duration::from_millis(33);
const HOLD_FRAME: Duration = Duration::from_millis(100);
const POPUP_MARGIN: f64 = 24.0;

pub fn run(args: BreakArgs) -> ExitCode {
    match show(args) {
        Ok(outcome) => ExitCode::from(exit_code(outcome)),
        Err(e) => {
            eprintln!("could not show the break: {e}");
            ExitCode::FAILURE
        }
    }
}

fn show(args: BreakArgs) -> Result<Outcome, Error> {
    let event_loop = EventLoop::new()?;
    let mut screen = Screen {
        model: Model::new(&args),
        fonts: Fonts::for_text(&format!("{}{}", args.title, args.text)),
        args,
        animate: backdrop::animations_enabled(),
        start: Instant::now(),
        panes: vec![],
        leaving: None,
        error: None,
    };
    event_loop.run_app(&mut screen)?;
    match (screen.error, screen.leaving) {
        (Some(e), _) => Err(e),
        (None, Some((outcome, _))) => Ok(outcome),
        (None, None) => Err("closed early".into()),
    }
}

/// One window: a whole monitor, or the popup.
struct Pane {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    /// Set when a scaling change may have moved the window.
    misplaced: bool,
    background: Option<Image>,
    cursor: (f32, f32),
    opacity: u8,
    /// What the window shows now, to repaint only what changed.
    painted: Option<Shown>,
}

/// Everything that changes during a break.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    seconds_left: u64,
    hold_progress: f32,
    eye_open: f32,
}

struct Screen {
    args: BreakArgs,
    fonts: Fonts,
    model: Model,
    /// Whether the eye may blink. The fade always runs.
    animate: bool,
    start: Instant,
    panes: Vec<Pane>,
    /// How the break ended, and when the closing fade began.
    leaving: Option<(Outcome, Instant)>,
    error: Option<Error>,
}

impl Screen {
    fn open(&mut self, el: &ActiveEventLoop) -> Result<(), Error> {
        let popup = self.args.style == BreakStyle::Popup;
        let mut places = vec![];
        if popup {
            places.push(popup_place(el)?);
        } else {
            let primary = el.primary_monitor();
            let mut monitors: Vec<_> = el.available_monitors().collect();
            monitors.sort_by_key(|m| Some(m) != primary.as_ref());
            places.extend(monitors.iter().map(|m| (m.position(), m.size())));
        }
        // Copy every monitor before the first window can appear in a picture.
        let backgrounds: Vec<_> = places
            .iter()
            .map(|(at, size)| {
                let copy = (!popup).then(|| backdrop::capture(at.x, at.y, size.width, size.height));
                copy.flatten().map(|image| blur::blurred(&image))
            })
            .collect();

        for ((position, size), background) in places.into_iter().zip(backgrounds) {
            let attributes = Window::default_attributes()
                .with_title("Eye break")
                .with_visible(false)
                .with_decorations(false)
                .with_resizable(false)
                .with_window_level(WindowLevel::AlwaysOnTop)
                .with_position(position)
                .with_inner_size(size);
            let window = Rc::new(el.create_window(attributes)?);
            let context = softbuffer::Context::new(window.clone())?;
            let surface = softbuffer::Surface::new(&context, window.clone())?;
            self.panes.push(Pane {
                window,
                surface,
                position,
                size,
                misplaced: true,
                background,
                cursor: (-1.0, -1.0),
                opacity: 0,
                painted: None,
            });
        }
        if self.panes.is_empty() {
            return Err("no monitor found".into());
        }
        self.start = Instant::now();
        for (n, pane) in self.panes.iter().enumerate() {
            if popup {
                backdrop::round_corners(&pane.window);
            }
            backdrop::show_transparent(&pane.window, n == 0 && !popup);
        }
        Ok(())
    }

    fn input(&mut self, input: Input) {
        if self.leaving.is_none() {
            let outcome = self.model.input(input, self.start.elapsed());
            self.leaving = outcome.map(|o| (o, Instant::now()));
        }
    }

    /// A press at the pane's last known pointer position.
    fn press(&mut self, index: usize) {
        let pane = &self.panes[index];
        let size = pane.window.inner_size();
        let view = view(&self.args, &self.fonts, self.shown(self.start.elapsed()), None);
        let hit = draw::buttons(size.width, size.height, &view)
            .into_iter()
            .find(|(_, rect)| rect.contains(pane.cursor.0, pane.cursor.1));
        match hit {
            Some((ButtonId::Snooze, _)) => self.input(Input::SnoozeClick),
            Some((ButtonId::Skip, _)) => self.input(Input::SkipClick),
            Some((ButtonId::Hold, _)) => self.input(Input::HoldButton { down: true }),
            None => {}
        }
    }

    fn shown(&self, now: Duration) -> Shown {
        Shown {
            seconds_left: self.model.seconds_left(now),
            hold_progress: self.model.hold_progress(now),
            eye_open: blink::openness(now, self.animate),
        }
    }

    fn paint(&mut self, index: usize, shown: Shown) -> Result<(), Error> {
        let pane = &mut self.panes[index];
        let PhysicalSize { width, height } = pane.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            return Ok(());
        };
        let view = view(&self.args, &self.fonts, shown, pane.background.as_ref());
        pane.surface.resize(w, h)?;
        let mut buffer = pane.surface.buffer_mut()?;
        match pane.painted {
            // The buffer still holds the last picture.
            Some(old) if buffer.age() == 1 => {
                for (part, changed) in [
                    (Part::Eye, old.eye_open != shown.eye_open),
                    (Part::Countdown, old.seconds_left != shown.seconds_left),
                    (Part::Hold, old.hold_progress != shown.hold_progress),
                ] {
                    if changed {
                        draw::draw(&mut buffer, width, height, &view, part);
                    }
                }
            }
            _ => draw::draw(&mut buffer, width, height, &view, Part::All),
        }
        buffer.present()?;
        pane.painted = Some(shown);
        Ok(())
    }

    /// Updates what is on screen and returns when to look again.
    fn advance(&mut self, el: &ActiveEventLoop) -> Result<Duration, Error> {
        let now = self.start.elapsed();
        if self.leaving.is_none() {
            self.leaving = self.model.tick(now).map(|o| (o, Instant::now()));
        }
        let opacity = match self.leaving {
            Some((_, since)) => {
                let opacity = fade::fade_out(since.elapsed());
                if opacity == 0 {
                    el.exit();
                }
                // An early exit may start before the screen has fully faded in.
                opacity.min(self.panes.iter().map(|p| p.opacity).max().unwrap_or(0))
            }
            None => fade::fade_in(now),
        };

        let shown = self.shown(now);
        for index in 0..self.panes.len() {
            if self.panes[index].painted != Some(shown) && self.leaving.is_none() {
                self.paint(index, shown)?;
            }
            let pane = &mut self.panes[index];
            if std::mem::take(&mut pane.misplaced) {
                backdrop::place(&pane.window, pane.position, pane.size);
            }
            if pane.opacity != opacity {
                pane.opacity = opacity;
                backdrop::set_opacity(&pane.window, opacity);
            }
        }

        Ok(if self.leaving.is_some() || now < fade::IN {
            FRAME
        } else if shown.hold_progress > 0.0 {
            HOLD_FRAME
        } else {
            let next_second = Duration::from_secs(shown.seconds_left.saturating_sub(1));
            let countdown = self.args.length.saturating_sub(next_second).saturating_sub(now);
            countdown.min(blink::still_for(now, self.animate).unwrap_or(BLINK_FRAME))
        })
    }

    fn fail(&mut self, el: &ActiveEventLoop, e: Error) {
        self.error = Some(e);
        el.exit();
    }
}

fn view<'a>(
    args: &'a BreakArgs,
    fonts: &'a Fonts,
    shown: Shown,
    background: Option<&'a Image>,
) -> View<'a> {
    View {
        background,
        fonts,
        title: &args.title,
        text: &args.text,
        popup: args.style == BreakStyle::Popup,
        strict: args.strict,
        seconds_left: shown.seconds_left,
        hold_progress: shown.hold_progress,
        eye_open: shown.eye_open,
    }
}

/// The bottom-right corner of the main monitor, clear of the taskbar.
fn popup_place(el: &ActiveEventLoop) -> Result<(PhysicalPosition<i32>, PhysicalSize<u32>), Error> {
    let monitor = el
        .primary_monitor()
        .or_else(|| el.available_monitors().next())
        .ok_or("no monitor found")?;
    let scale = monitor.scale_factor();
    let (x, y, w, h) = backdrop::work_area().unwrap_or_else(|| {
        let (at, size) = (monitor.position(), monitor.size());
        (at.x, at.y, size.width as i32, size.height as i32)
    });
    let size = PhysicalSize::new(
        (f64::from(draw::POPUP.0) * scale) as u32,
        (f64::from(draw::POPUP.1) * scale) as u32,
    );
    let margin = (POPUP_MARGIN * scale) as i32;
    let at = PhysicalPosition::new(
        x + w - size.width as i32 - margin,
        y + h - size.height as i32 - margin,
    );
    Ok((at, size))
}

impl ApplicationHandler for Screen {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.panes.is_empty() {
            if let Err(e) = self.open(el) {
                self.fail(el, e);
            }
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(index) = self.panes.iter().position(|p| p.window.id() == id) else { return };
        match event {
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => {
                self.panes[index].painted = None;
            }
            WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } => {
                // Keep covering exactly the area that was asked for.
                let _ = inner_size_writer.request_inner_size(self.panes[index].size);
                self.panes[index].misplaced = true;
                self.panes[index].painted = None;
            }
            // Synthetic presses are keys that were already down when the window got focus.
            WindowEvent::KeyboardInput { event, is_synthetic, .. }
                if !event.repeat && !(is_synthetic && event.state == ElementState::Pressed) =>
            {
                let down = event.state == ElementState::Pressed;
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => self.input(Input::Escape { down }),
                    Key::Character("s" | "S") if down => self.input(Input::SnoozeKey),
                    _ => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.panes[index].cursor = (position.x as f32, position.y as f32);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => self.press(index),
                ElementState::Released => self.input(Input::HoldButton { down: false }),
            },
            // Fingers and pens never arrive as mouse input.
            WindowEvent::Touch(touch) => match touch.phase {
                TouchPhase::Started => {
                    self.panes[index].cursor = (touch.location.x as f32, touch.location.y as f32);
                    self.press(index);
                }
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    self.input(Input::HoldButton { down: false });
                }
                TouchPhase::Moved => {}
            },
            WindowEvent::CursorLeft { .. } => self.input(Input::HoldButton { down: false }),
            WindowEvent::Focused(false) => self.input(Input::FocusLost),
            WindowEvent::CloseRequested => self.input(Input::CloseRequested),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.panes.is_empty() {
            return;
        }
        match self.advance(el) {
            Ok(wait) => el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait)),
            Err(e) => self.fail(el, e),
        }
    }
}
