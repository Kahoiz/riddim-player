//! Buttons below the picture of the window that Windows shows over the taskbar.
//! https://learn.microsoft.com/windows/win32/shell/taskbar-extensions

use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    rc::Rc,
};

use anyhow::{Context as _, Result, ensure};
use eframe::egui::Context;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{
                DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS,
                THB_ICON, THB_TOOLTIP, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList,
            },
            WindowsAndMessaging::{
                CreateIcon, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, RegisterWindowMessageW,
                SM_CXICON, SendMessageW, WM_COMMAND, WM_NCDESTROY, WM_SETICON,
            },
        },
    },
    core::{Owned, w},
};

use crate::{
    icons::Icon,
    mark,
    pictures::{Colors, on_disc},
};

const SUBCLASS: usize = 1;
/// In pixels each way. Windows scales it to what the taskbar shows.
const MARK_SIZE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    /// Plays or pauses.
    Toggle,
    Next,
}

impl Button {
    const ALL: [Self; 3] = [Self::Previous, Self::Toggle, Self::Next];

    /// The one that `message` tells of a click on.
    fn clicked(message: u32, parameter: WPARAM) -> Option<Self> {
        let (id, event) = (parameter.0 & 0xffff, parameter.0 >> 16 & 0xffff);
        let is_click = message == WM_COMMAND && event == THBN_CLICKED as usize;
        Self::ALL.get(id).copied().filter(|_| is_click)
    }
}

pub struct Taskbar {
    window: HWND,
    buttons: Rc<Buttons>,
    /// The icon of the window, which has to outlive its use.
    mark: RefCell<Option<Owned<HICON>>>,
}

impl Taskbar {
    /// Only on the thread of `window`. Clicks repaint `context`.
    pub fn attach(window: *mut c_void, context: &Context, colors: Colors) -> Result<Self> {
        let window = HWND(window);
        // SAFETY: the thread of a window with drag and drop has started COM.
        let taskbar = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }
            .context("connecting to the taskbar")?;
        let buttons = Rc::new(Buttons {
            taskbar,
            // SAFETY: the name is a constant.
            taskbar_is_ready: unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) },
            are_there: Cell::new(false),
            is_playing: Cell::new(false),
            colors: Cell::new(colors),
            pictures: RefCell::new(None),
            clicked: RefCell::new(Vec::new()),
            context: context.clone(),
        });
        let data = Rc::into_raw(buttons.clone());
        // SAFETY: `data` is alive until the window is gone, when `listen` frees it.
        let is_listening =
            unsafe { SetWindowSubclass(window, Some(listen), SUBCLASS, data as usize) };
        if !is_listening.as_bool() {
            // SAFETY: nothing else has taken it.
            drop(unsafe { Rc::from_raw(data) });
        }
        ensure!(is_listening.as_bool(), "the taskbar buttons cannot listen");
        Ok(Self {
            window,
            buttons,
            mark: RefCell::new(None),
        })
    }

    pub fn take_clicked(&self) -> Vec<Button> {
        self.buttons.clicked.take()
    }

    /// The button of the window in the taskbar shows the large icon of the
    /// window, which only Windows itself lets a running program change.
    pub fn wear(&self, color: [u8; 3]) -> Result<()> {
        let pixels: Vec<u8> = mark::image(MARK_SIZE, color)
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[red, green, blue, opacity]| [blue, green, red, opacity])
            .collect();
        let mask = vec![0; pixels.len()];
        let size = i32::try_from(MARK_SIZE)?;
        // SAFETY: both have at least as many bytes as an icon of this size takes,
        // and nothing else owns the icon.
        let icon = unsafe {
            let icon = CreateIcon(None, size, size, 1, 32, mask.as_ptr(), pixels.as_ptr());
            Owned::new(icon.context("making the icon of the window")?)
        };
        for which in [ICON_BIG, ICON_SMALL] {
            // SAFETY: the icon is kept below for as long as the window shows it.
            unsafe {
                SendMessageW(
                    self.window,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
        // The one before is freed only now, when nothing shows it any more.
        self.mark.replace(Some(icon));
        Ok(())
    }

    pub fn show(&self, is_playing: bool, colors: Colors) {
        let was_playing = self.buttons.is_playing.replace(is_playing);
        let had_colors = self.buttons.colors.replace(colors);
        let is_same = (was_playing, had_colors) == (is_playing, colors);
        if !is_same && self.buttons.are_there.get() {
            self.buttons.put(self.window);
        }
    }
}

struct Buttons {
    taskbar: ITaskbarList3,
    /// The message that the window has its place in the taskbar, which also
    /// comes when the taskbar has started again.
    taskbar_is_ready: u32,
    are_there: Cell<bool>,
    is_playing: Cell<bool>,
    colors: Cell<Colors>,
    pictures: RefCell<Option<Rc<Pictures>>>,
    clicked: RefCell<Vec<Button>>,
    context: Context,
}

impl Buttons {
    fn put(&self, window: HWND) {
        if let Err(error) = self.try_to_put(window) {
            log::warn!("the taskbar buttons: {error:#}");
        }
    }

    fn try_to_put(&self, window: HWND) -> Result<()> {
        let pictures = self.pictures()?;
        let (toggle, toggle_name) = if self.is_playing.get() {
            (&pictures.pause, "Pause")
        } else {
            (&pictures.play, "Play")
        };
        let buttons = [
            button(Button::Previous, &pictures.previous, "Previous"),
            button(Button::Toggle, toggle, toggle_name),
            button(Button::Next, &pictures.next, "Next"),
        ];
        // Messages can come in during these calls, so nothing is borrowed here.
        // SAFETY: the taskbar copies the icons, which live as long as `pictures`.
        unsafe {
            if self.are_there.get() {
                self.taskbar.ThumbBarUpdateButtons(window, &buttons)?;
            } else {
                self.taskbar.ThumbBarAddButtons(window, &buttons)?;
            }
        }
        self.are_there.set(true);
        Ok(())
    }

    /// Drawn again only for other colours.
    fn pictures(&self) -> Result<Rc<Pictures>> {
        let colors = self.colors.get();
        let mut drawn = self.pictures.borrow_mut();
        if let Some(pictures) = drawn.as_ref().filter(|drawn| drawn.colors == colors) {
            return Ok(pictures.clone());
        }
        let pictures = Rc::new(Pictures::draw(colors)?);
        *drawn = Some(pictures.clone());
        Ok(pictures)
    }
}

struct Pictures {
    colors: Colors,
    previous: Owned<HICON>,
    play: Owned<HICON>,
    pause: Owned<HICON>,
    next: Owned<HICON>,
}

impl Pictures {
    fn draw(colors: Colors) -> Result<Self> {
        Ok(Self {
            colors,
            previous: picture(Icon::Previous, colors)?,
            play: picture(Icon::Play, colors)?,
            pause: picture(Icon::Pause, colors)?,
            next: picture(Icon::Next, colors)?,
        })
    }
}

/// In the size the taskbar asks for.
fn picture(icon: Icon, colors: Colors) -> Result<Owned<HICON>> {
    // SAFETY: only reads a setting of the system.
    let size = unsafe { GetSystemMetrics(SM_CXICON) };
    let pixels: Vec<u8> = on_disc(icon, colors, usize::try_from(size)?)
        .iter()
        .flat_map(|pixel| {
            let [red, green, blue, alpha] = pixel.to_srgba_unmultiplied();
            [blue, green, red, alpha]
        })
        .collect();
    // One bit for each pixel, which counts only for icons without transparency.
    let mask = vec![0; pixels.len()];
    // SAFETY: both have at least as many bytes as an icon of this size takes,
    // and nothing else owns the icon.
    unsafe {
        let icon = CreateIcon(None, size, size, 1, 32, mask.as_ptr(), pixels.as_ptr())
            .context("making an icon")?;
        Ok(Owned::new(icon))
    }
}

fn button(button: Button, picture: &Owned<HICON>, name: &str) -> THUMBBUTTON {
    let mut made = THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: button as u32,
        hIcon: **picture,
        dwFlags: THBF_ENABLED,
        ..THUMBBUTTON::default()
    };
    for (to, from) in made.szTip.iter_mut().zip(name.encode_utf16()) {
        *to = from;
    }
    made
}

/// Sees the messages of the window before the window does.
unsafe extern "system" fn listen(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let data = data as *const Buttons;
    if message == WM_NCDESTROY {
        // SAFETY: this is the last message of the window, so nothing uses `data`
        // after it.
        unsafe {
            let _ = RemoveWindowSubclass(window, Some(listen), SUBCLASS);
            drop(Rc::from_raw(data));
        }
    } else {
        // SAFETY: `data` is alive until the message above.
        let buttons = unsafe { &*data };
        if message == buttons.taskbar_is_ready {
            buttons.are_there.set(false);
            buttons.put(window);
        } else if let Some(button) = Button::clicked(message, first) {
            buttons.clicked.borrow_mut().push(button);
            buttons.context.request_repaint();
            return LRESULT(0);
        }
    }
    // SAFETY: passes on what the window was sent.
    unsafe { DefSubclassProc(window, message, first, second) }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use eframe::egui::Color32;
    use windows::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
            SendMessageW, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        },
    };

    use super::*;

    const COLORS: Colors = Colors {
        disc: Color32::from_rgb(64, 160, 255),
        icon: Color32::from_rgb(27, 27, 27),
    };

    fn open_window() -> HWND {
        // SAFETY: every argument is a constant or optional.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("Riddim's test"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                300,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    fn answer_messages() {
        let mut message = MSG::default();
        // SAFETY: `message` is there to be written to.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: it was just filled in.
            unsafe { DispatchMessageW(&message) };
        }
    }

    #[test]
    fn the_taskbar_takes_the_buttons_and_clicks_arrive() {
        let window = open_window();
        let taskbar = Taskbar::attach(window.0, &Context::default(), COLORS).unwrap();
        let started = Instant::now();
        while !taskbar.buttons.are_there.get() {
            assert!(started.elapsed() < Duration::from_secs(10), "no buttons");
            answer_messages();
            std::thread::sleep(Duration::from_millis(10));
        }
        taskbar.buttons.is_playing.set(true);
        taskbar.buttons.try_to_put(window).unwrap();

        let send = |id: usize, event: u32| {
            let parameter = WPARAM(id | (event as usize) << 16);
            // SAFETY: the window is open, and the message has no pointers.
            unsafe { SendMessageW(window, WM_COMMAND, Some(parameter), None) };
        };
        send(1, THBN_CLICKED);
        send(2, THBN_CLICKED);
        send(3, THBN_CLICKED);
        send(0, 0);
        assert_eq!(taskbar.take_clicked(), [Button::Toggle, Button::Next]);
        assert_eq!(taskbar.take_clicked(), []);

        let buttons = Rc::downgrade(&taskbar.buttons);
        drop(taskbar);
        // SAFETY: it was opened on this thread.
        unsafe { DestroyWindow(window) }.unwrap();
        assert!(buttons.upgrade().is_none(), "freed with the window");
    }
}
