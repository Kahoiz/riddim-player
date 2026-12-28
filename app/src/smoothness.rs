//! Sends a real window the messages of a fast mouse and a scroll wheel, and
//! measures how long each takes to reach the screen.

use std::{
    fs::{self, File},
    io::Write,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use eframe::{
    Renderer,
    egui::{self, Event, Modifiers, MouseWheelUnit, Pos2, TouchPhase, ViewportBuilder, vec2},
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{FILETIME, HWND},
    System::Threading::{GetCurrentProcess, GetProcessTimes},
    UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_MOUSEMOVE},
};

use crate::{
    covers::Covers,
    model::{Links, List, Track},
    settings::Settings,
    store::Store,
    ui::App,
    worker::decode,
};

const TITLE: &str = "Smoothness test";
const SONGS: usize = 5_000;
const WARM_UP: Duration = Duration::from_secs(1);
const DURATION: Duration = Duration::from_secs(5);
const MOUSE_INTERVAL: Duration = Duration::from_millis(1);
const MOVES_PER_SCROLL: usize = 16;
const LEFT: usize = 300;
const WIDTH: usize = 700;

struct Move {
    at: Instant,
    position: Pos2,
    scrolls: bool,
}

/// Moves the window has not drawn yet.
type Moves = Arc<Mutex<Vec<Move>>>;

struct Test {
    app: App,
    moves: Moves,
    mouse: Arc<AtomicBool>,
    started: Instant,
    cpu_at_start: Duration,
    /// The oldest move in the frame being drawn.
    drawing_move: Option<Instant>,
    frames: Vec<Instant>,
    delays: Vec<Duration>,
    name: String,
    report: File,
}

/// Added to the drawing method to measure a window nobody touches.
const UNTOUCHED: &str = "-untouched";

pub fn run(name: &str, store: Store) -> Result<()> {
    let drawing = name.strip_suffix(UNTOUCHED).unwrap_or(name);
    let is_touched = drawing == name;
    let mut options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([1100.0, 720.0]),
        ..Default::default()
    };
    match drawing {
        "opengl" => options.renderer = Renderer::Glow,
        "opengl-no-vsync" => {
            options.renderer = Renderer::Glow;
            options.glow_options.vsync = false;
        }
        "directx" => options.renderer = Renderer::Wgpu,
        "directx-low-latency" => {
            options.renderer = Renderer::Wgpu;
            options.wgpu_options.surface.present_mode = wgpu::PresentMode::Mailbox;
            options.wgpu_options.surface.desired_maximum_frame_latency = Some(1);
        }
        _ => bail!("unknown drawing method {drawing:?}"),
    }
    let report = File::options()
        .create(true)
        .append(true)
        .open(store.root().join("smoothness.txt"))?;
    let name = name.to_owned();
    eframe::run_native(
        "smoothness-test",
        options,
        Box::new(move |creation| {
            Ok(Box::new(Test::new(
                &creation.egui_ctx,
                store,
                name,
                is_touched,
                report,
            )?))
        }),
    )
    .map_err(|error| anyhow::anyhow!("opening the window: {error}"))
}

impl Test {
    fn new(
        context: &egui::Context,
        store: Store,
        name: String,
        is_touched: bool,
        report: File,
    ) -> Result<Self> {
        Settings::default().apply(context);
        let mut covers = Covers::default();
        let mut cover_ids = Vec::new();
        for entry in fs::read_dir(store.root().join("covers"))?.take(200) {
            let id = entry?.file_name().to_string_lossy().into_owned();
            let image = decode(&fs::read(store.cover_path(&id)?)?)?;
            covers.loaded(context, id.clone(), image);
            cover_ids.push(id);
        }
        let list = |name: String| List {
            uri: name.clone(),
            name,
        };
        let tracks = (0..SONGS)
            .map(|index| Track {
                uri: format!("spotify:track:{index}"),
                title: format!("Song number {index} with a fairly long title"),
                artists: format!("Artist {}, Another Artist", index % 97),
                album: format!("Album {}", index % 311),
                duration_ms: 200_000,
                cover: cover_ids.get(index % cover_ids.len().max(1)).cloned(),
                links: Some(Links {
                    artists: vec![
                        list(format!("Artist {}", index % 97)),
                        list("Another Artist".into()),
                    ],
                    album: list(format!("Album {}", index % 311)),
                }),
            })
            .collect();

        let moves = Moves::default();
        let mouse = Arc::new(AtomicBool::new(true));
        if is_touched {
            let (moves, mouse) = (moves.clone(), mouse.clone());
            let context = context.clone();
            thread::spawn(move || move_mouse(&context, &moves, &mouse));
        }
        Ok(Self {
            app: App::offline(store, tracks, covers)?,
            moves,
            mouse,
            started: Instant::now(),
            cpu_at_start: cpu_time()?,
            drawing_move: None,
            frames: Vec::new(),
            delays: Vec::new(),
            name,
            report,
        })
    }

    /// Called as a frame starts, when the one before it is on its way out.
    fn measure(&mut self) {
        let drawn = self.drawing_move.take();
        if self.started.elapsed() < WARM_UP {
            self.cpu_at_start = cpu_time().unwrap_or_default();
            return;
        }
        self.frames.push(Instant::now());
        self.delays.extend(drawn.map(|at| at.elapsed()));
    }

    fn write_report(&mut self) -> Result<()> {
        let mut gaps: Vec<Duration> = self
            .frames
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        let cpu = cpu_time()?.saturating_sub(self.cpu_at_start);
        writeln!(
            self.report,
            "{:<26} frames {:>5}  gap {}  mouse delay {}  cpu {:.0}%",
            self.name,
            self.frames.len(),
            summary(&mut gaps),
            summary(&mut self.delays),
            100.0 * cpu.as_secs_f64() / DURATION.as_secs_f64(),
        )?;
        Ok(())
    }
}

impl eframe::App for Test {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.measure();
        // Windows sees that the real pointer is not here and says so.
        input.events.retain(|event| {
            !matches!(
                event,
                Event::PointerGone | Event::PointerMoved(_) | Event::MouseWheel { .. }
            )
        });
        let moves = std::mem::take(&mut *self.moves.lock().unwrap_or_else(PoisonError::into_inner));
        self.drawing_move = moves.first().map(|first| first.at);
        for step in moves {
            input.events.push(Event::PointerMoved(step.position));
            if step.scrolls {
                input.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0.0, -1.0),
                    phase: TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source: egui::MouseWheelSource::Wheel,
                });
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        self.app.ui(ui, frame);
        if self.started.elapsed() > WARM_UP + DURATION && self.mouse.swap(false, Ordering::Relaxed)
        {
            if let Err(error) = self.write_report() {
                log::error!("{error:#}");
            }
            context.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Wakes the window as often as a real mouse does.
#[cfg(windows)]
struct Window(HWND);

#[cfg(windows)]
impl Window {
    fn new(_: &egui::Context) -> Self {
        Self(std::ptr::null_mut())
    }

    fn mouse_moved(&mut self, x: usize, y: usize) {
        if self.0.is_null() {
            let title: Vec<u16> = TITLE.encode_utf16().chain([0]).collect();
            // SAFETY: `title` is a zero-terminated string that outlives the call.
            self.0 = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        }
        // SAFETY: posting plain integers to our own window; a stale handle only fails.
        unsafe { PostMessageW(self.0, WM_MOUSEMOVE, 0, ((y << 16) | x) as isize) };
    }
}

/// Wakes the window as often as a real mouse does. Sending other programs
/// mouse events needs the user's permission on macOS, so it asks for a frame.
#[cfg(unix)]
struct Window(egui::Context);

#[cfg(unix)]
impl Window {
    fn new(context: &egui::Context) -> Self {
        Self(context.clone())
    }

    fn mouse_moved(&mut self, _: usize, _: usize) {
        self.0.request_repaint();
    }
}

fn move_mouse(context: &egui::Context, moves: &Moves, running: &AtomicBool) {
    let mut window = Window::new(context);
    let mut step = 0;
    let started = Instant::now();
    while running.load(Ordering::Relaxed) {
        let (x, y) = (LEFT + step % WIDTH, 200 + step % 300);
        moves
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Move {
                at: Instant::now(),
                position: Pos2::new(x as f32, y as f32),
                scrolls: step % MOVES_PER_SCROLL == 0,
            });
        window.mouse_moved(x, y);
        step += 1;
        let next = started + MOUSE_INTERVAL * step as u32;
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

#[cfg(windows)]
fn cpu_time() -> Result<Duration> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: all four pointers are valid for the call.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error()).context("reading the CPU time");
    }
    let ticks =
        |time: &FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Ok(Duration::from_nanos(
        100 * (ticks(&times[2]) + ticks(&times[3])),
    ))
}

#[cfg(unix)]
fn cpu_time() -> Result<Duration> {
    // SAFETY: all zeros is a valid `rusage`.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer is valid for the call.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return Err(std::io::Error::last_os_error()).context("reading the CPU time");
    }
    let duration = |time: libc::timeval| {
        Duration::from_secs(time.tv_sec as u64) + Duration::from_micros(time.tv_usec as u64)
    };
    Ok(duration(usage.ru_utime) + duration(usage.ru_stime))
}

fn summary(values: &mut [Duration]) -> String {
    values.sort();
    let at = |share: f64| {
        let index = (values.len() as f64 * share) as usize;
        values
            .get(index.min(values.len().saturating_sub(1)))
            .map_or(0.0, |value| value.as_secs_f64() * 1000.0)
    };
    format!("{:.1}/{:.1}/{:.1} ms", at(0.5), at(0.95), at(1.0))
}
