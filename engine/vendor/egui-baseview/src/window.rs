use std::time::Instant;

use baseview::{
    Event, EventStatus, PhySize, Window, WindowHandle, WindowHandler, WindowOpenOptions,
    WindowScalePolicy,
};
use copypasta::ClipboardProvider;
use egui::{pos2, vec2, Pos2, Rect, Rgba, ViewportCommand};
use keyboard_types::Modifiers;
use raw_window_handle::HasRawWindowHandle;

use crate::{renderer::Renderer, GraphicsConfig};

pub struct Queue<'a> {
    bg_color: &'a mut Rgba,
    close_requested: &'a mut bool,
    physical_size: &'a mut PhySize,
}

impl<'a> Queue<'a> {
    pub(crate) fn new(
        bg_color: &'a mut Rgba,
        close_requested: &'a mut bool,
        physical_size: &'a mut PhySize,
    ) -> Self {
        Self {
            bg_color,
            //renderer,
            //repaint_requested,
            close_requested,
            physical_size,
        }
    }

    /// Set the background color.
    pub fn bg_color(&mut self, bg_color: Rgba) {
        *self.bg_color = bg_color;
    }

    /// Set size of the window.
    pub fn resize(&mut self, physical_size: PhySize) {
        *self.physical_size = physical_size;
    }

    /// Close the window.
    pub fn close_window(&mut self) {
        *self.close_requested = true;
    }
}

struct OpenSettings {
    scale_policy: WindowScalePolicy,
    logical_width: f64,
    logical_height: f64,
    title: String,
}

impl OpenSettings {
    fn new(settings: &WindowOpenOptions) -> Self {
        // WindowScalePolicy does not implement copy/clone.
        let scale_policy = match &settings.scale {
            WindowScalePolicy::SystemScaleFactor => WindowScalePolicy::SystemScaleFactor,
            WindowScalePolicy::ScaleFactor(scale) => WindowScalePolicy::ScaleFactor(*scale),
        };

        Self {
            scale_policy,
            logical_width: settings.size.width,
            logical_height: settings.size.height,
            title: settings.title.clone(),
        }
    }
}

/// Handles an egui-baseview application
pub struct EguiWindow<State, U>
where
    State: 'static + Send,
    U: FnMut(&egui::Context, &mut Queue, &mut State),
    U: 'static + Send,
{
    user_state: Option<State>,
    user_update: U,

    egui_ctx: egui::Context,
    viewport_id: egui::ViewportId,
    start_time: Instant,
    egui_input: egui::RawInput,
    pointer_pos_in_points: Option<egui::Pos2>,
    current_cursor_icon: baseview::MouseCursor,

    renderer: Renderer,

    clipboard_ctx: Option<copypasta::ClipboardContext>,

    physical_size: PhySize,
    scale_policy: WindowScalePolicy,
    /// Physical pixels per window point, and window points per egui point (NeoV8: see `DesignWidth`)
    scale: WindowScale,
    bg_color: Rgba,
    close_requested: bool,
    repaint_after: Option<Instant>,
    /// NeoV8: texture changes of passes that were not drawn
    undrawn_textures: egui::TexturesDelta,
}

impl<State, U> EguiWindow<State, U>
where
    State: 'static + Send,
    U: FnMut(&egui::Context, &mut Queue, &mut State),
    U: 'static + Send,
{
    fn new<B>(
        window: &mut baseview::Window<'_>,
        open_settings: OpenSettings,
        graphics_config: GraphicsConfig,
        mut build: B,
        update: U,
        mut state: State,
    ) -> EguiWindow<State, U>
    where
        B: FnMut(&egui::Context, &mut Queue, &mut State),
        B: 'static + Send,
    {
        let renderer = Renderer::new(window, graphics_config).unwrap_or_else(|err| {
            // TODO: better error log and not panicking, but that's gonna require baseview changes
            log::error!("oops! the gpu backend couldn't initialize! \n {err}");
            panic!("gpu backend failed to initialize: \n {err}")
        });
        let egui_ctx = egui::Context::default();

        // Assume scale for now until there is an event with a new one.
        let pixels_per_point = match open_settings.scale_policy {
            WindowScalePolicy::ScaleFactor(scale) => scale,
            WindowScalePolicy::SystemScaleFactor => 1.0,
        } as f32;
        let screen_rect = Rect::from_min_size(
            Pos2::new(0f32, 0f32),
            vec2(
                open_settings.logical_width as f32,
                open_settings.logical_height as f32,
            ),
        );

        let viewport_info = egui::ViewportInfo {
            parent: None,
            title: Some(open_settings.title),
            native_pixels_per_point: Some(pixels_per_point),
            focused: Some(true),
            inner_rect: Some(screen_rect),
            ..Default::default()
        };
        let viewport_id = egui::ViewportId::default();

        let mut egui_input = egui::RawInput {
            max_texture_side: Some(renderer.max_texture_side()),
            screen_rect: Some(screen_rect),
            ..Default::default()
        };
        let _ = egui_input.viewports.insert(viewport_id, viewport_info);

        let mut physical_size = PhySize {
            width: (open_settings.logical_width * pixels_per_point as f64).round() as u32,
            height: (open_settings.logical_height * pixels_per_point as f64).round() as u32,
        };

        let mut bg_color = Rgba::BLACK;
        let mut close_requested = false;
        let mut queue = Queue::new(&mut bg_color, &mut close_requested, &mut physical_size);
        (build)(&egui_ctx, &mut queue, &mut state);

        let clipboard_ctx = match copypasta::ClipboardContext::new() {
            Ok(clipboard_ctx) => Some(clipboard_ctx),
            Err(e) => {
                log::error!("Failed to initialize clipboard: {}", e);
                None
            }
        };

        let start_time = Instant::now();

        Self {
            user_state: Some(state),
            user_update: update,

            egui_ctx,
            viewport_id,
            start_time,
            egui_input,
            pointer_pos_in_points: None,
            current_cursor_icon: baseview::MouseCursor::Default,

            renderer,

            clipboard_ctx,

            physical_size,
            scale: WindowScale { native: pixels_per_point, zoom: 1.0 },
            scale_policy: open_settings.scale_policy,
            bg_color,
            close_requested,
            repaint_after: Some(start_time),
            undrawn_textures: Default::default(),
        }
    }

    /// Open a new child window.
    ///
    /// * `parent` - The parent window.
    /// * `settings` - The settings of the window.
    /// * `state` - The initial state of your application.
    /// * `build` - Called once before the first frame. Allows you to do setup code and to
    /// call `ctx.set_fonts()`. Optional.
    /// * `update` - Called before each frame. Here you should update the state of your
    /// application and build the UI.
    pub fn open_parented<P, B>(
        parent: &P,
        #[allow(unused_mut)] mut settings: WindowOpenOptions,
        graphics_config: GraphicsConfig,
        state: State,
        build: B,
        update: U,
    ) -> WindowHandle
    where
        P: HasRawWindowHandle,
        B: FnMut(&egui::Context, &mut Queue, &mut State),
        B: 'static + Send,
    {
        #[cfg(feature = "opengl")]
        if settings.gl_config.is_none() {
            settings.gl_config = Some(Default::default());
        }

        let open_settings = OpenSettings::new(&settings);

        Window::open_parented(
            parent,
            settings,
            move |window: &mut baseview::Window<'_>| -> EguiWindow<State, U> {
                EguiWindow::new(window, open_settings, graphics_config, build, update, state)
            },
        )
    }

    /// Open a new window that blocks the current thread until the window is destroyed.
    ///
    /// * `settings` - The settings of the window.
    /// * `state` - The initial state of your application.
    /// * `build` - Called once before the first frame. Allows you to do setup code and to
    /// call `ctx.set_fonts()`. Optional.
    /// * `update` - Called before each frame. Here you should update the state of your
    /// application and build the UI.
    pub fn open_blocking<B>(
        #[allow(unused_mut)] mut settings: WindowOpenOptions,
        graphics_config: GraphicsConfig,
        state: State,
        build: B,
        update: U,
    ) where
        B: FnMut(&egui::Context, &mut Queue, &mut State),
        B: 'static + Send,
    {
        #[cfg(feature = "opengl")]
        if settings.gl_config.is_none() {
            settings.gl_config = Some(Default::default());
        }

        let open_settings = OpenSettings::new(&settings);

        Window::open_blocking(
            settings,
            move |window: &mut baseview::Window<'_>| -> EguiWindow<State, U> {
                EguiWindow::new(window, open_settings, graphics_config, build, update, state)
            },
        )
    }

    /// Update the pressed key modifiers when a mouse event has sent a new set of modifiers.
    fn update_modifiers(&mut self, modifiers: &Modifiers) {
        self.egui_input.modifiers = egui_modifiers(modifiers);
    }
}

impl<State, U> WindowHandler for EguiWindow<State, U>
where
    State: 'static + Send,
    U: FnMut(&egui::Context, &mut Queue, &mut State),
    U: 'static + Send,
{
    fn on_frame(&mut self, window: &mut Window) {
        let Some(state) = &mut self.user_state else {
            return;
        };

        // NeoV8: baseview does not report a display with another density when the window's size in pixels happens to
        // be the one it last reported. It does not count sizes the application set itself, so that is common after
        // zooming (200 % on a normal display has the pixels of 100 % on a retina one).
        #[cfg(target_os = "macos")]
        let usable_screen = {
            let now = appkit_window(window);
            if let (Some(w), WindowScalePolicy::SystemScaleFactor) = (&now, self.scale_policy) {
                let size = PhySize {
                    width: (w.size.0 * w.native).round() as u32,
                    height: (w.size.1 * w.native).round() as u32,
                };
                if w.native as f32 != self.scale.native || size != self.physical_size {
                    self.scale.native = w.native as f32;
                    self.physical_size = size;
                    self.repaint_after = Some(Instant::now());
                }
            }
            now.and_then(|w| w.usable_screen)
        };
        #[cfg(not(target_os = "macos"))]
        let usable_screen = None;

        // NeoV8: when the application stored an idle check (an `IdleCheck` in the context's temp data under
        // `idle_check_id()`), skip the whole egui pass on frames with no input, no due or requested repaint and
        // nothing changed according to the check (see NEOV8.md).
        let check = self
            .egui_ctx
            .data(|d| d.get_temp::<IdleCheck>(idle_check_id()));
        if let Some(check) = check {
            let now = Instant::now();
            let busy = !self.egui_input.events.is_empty()
                || self.repaint_after.is_some_and(|t| now >= t)
                || self.egui_ctx.has_requested_repaint()
                || now.duration_since(self.start_time).as_secs_f32() < 1.0
                || (check.0)();
            if !busy {
                return;
            }
        }

        self.egui_input.time = Some(self.start_time.elapsed().as_secs_f64());
        // NeoV8: the zoom is part of the pixel density egui works with. Setting egui's own zoom factor instead
        // would lay out one pass for the previous window size on every change.
        let design = self
            .egui_ctx
            .data(|d| d.get_temp::<DesignWidth>(design_width_id()))
            .map(|d| d.0);
        let new_zoom = zoom(self.physical_size.width as f32 / self.scale.native, design);
        if self.scale.set_zoom(new_zoom, &mut self.pointer_pos_in_points) {
            self.egui_input.events.extend(self.pointer_pos_in_points.map(egui::Event::PointerMoved));
        }
        let scale = self.scale;
        self.egui_ctx
            .data_mut(|d| d.insert_temp(window_scale_id(), scale));
        let screen_rect =
            calculate_screen_rect(self.physical_size, scale.pixels_per_point().recip());
        self.egui_input.screen_rect = Some(screen_rect);
        if let Some(info) = self.egui_input.viewports.get_mut(&self.viewport_id) {
            info.native_pixels_per_point = Some(scale.pixels_per_point());
            info.inner_rect = Some(screen_rect);
            info.monitor_size = usable_screen;
        }

        self.egui_ctx.begin_pass(self.egui_input.take());

        let size_before = self.physical_size;
        //let mut repaint_requested = false;
        let mut queue = Queue::new(
            &mut self.bg_color,
            &mut self.close_requested,
            &mut self.physical_size,
        );

        (self.user_update)(&self.egui_ctx, &mut queue, state);

        if self.close_requested {
            window.close();
        }

        // Prevent data from being allocated every frame by storing this
        // in a member field.
        let mut full_output = self.egui_ctx.end_pass();

        let Some(viewport_output) = full_output.viewport_output.get(&self.viewport_id) else {
            // The main window was closed by egui.
            window.close();
            return;
        };

        for command in viewport_output.commands.iter() {
            match command {
                ViewportCommand::Close => {
                    window.close();
                }
                ViewportCommand::InnerSize(size) => window.resize(baseview::Size {
                    width: size.x.max(1.0) as f64,
                    height: size.y.max(1.0) as f64,
                }),
                _ => {}
            }
        }

        // NeoV8: when this pass changed the window's size, show its picture stretched to the new size, and draw
        // the sharp one in the next frame.
        let resized = self.physical_size != size_before;
        if resized {
            let new_zoom = zoom(self.physical_size.width as f32 / self.scale.native, design);
            if self.scale.set_zoom(new_zoom, &mut self.pointer_pos_in_points) {
                self.egui_input.events.extend(self.pointer_pos_in_points.map(egui::Event::PointerMoved));
            }
            self.repaint_after = Some(Instant::now());
        }

        // NeoV8: egui reports a new or freed texture once, also when this pass is not going to be drawn
        self.undrawn_textures.append(std::mem::take(&mut full_output.textures_delta));

        let now = Instant::now();
        let do_repaint_now = if let Some(t) = self.repaint_after {
            now >= t || viewport_output.repaint_delay.is_zero()
        } else {
            viewport_output.repaint_delay.is_zero()
        };

        if do_repaint_now {
            full_output.textures_delta = std::mem::take(&mut self.undrawn_textures);
            self.renderer.render(
                #[cfg(feature = "opengl")]
                window,
                self.bg_color,
                self.physical_size,
                self.scale.pixels_per_point(),
                &mut self.egui_ctx,
                &mut full_output,
            );

            self.repaint_after = resized.then_some(now);
        } else if let Some(repaint_after) = now.checked_add(viewport_output.repaint_delay) {
            // Schedule to repaint after the requested time has elapsed.
            self.repaint_after = Some(repaint_after);
        }

        for command in full_output.platform_output.commands {
            match command {
                egui::OutputCommand::CopyText(text) => {
                    if let Some(clipboard_ctx) = &mut self.clipboard_ctx {
                        if let Err(err) = clipboard_ctx.set_contents(text) {
                            log::error!("Copy/Cut error: {}", err);
                        }
                    }
                }
                egui::OutputCommand::CopyImage(_) => {
                    log::warn!("Copying images is not supported in egui_baseview.");
                }
                egui::OutputCommand::OpenUrl(open_url) => {
                    if let Err(err) = open::that_detached(&open_url.url) {
                        log::error!("Open error: {}", err);
                    }
                }
            }
        }

        let cursor_icon =
            crate::translate::translate_cursor_icon(full_output.platform_output.cursor_icon);
        if self.current_cursor_icon != cursor_icon {
            self.current_cursor_icon = cursor_icon;

            // TODO: Set mouse cursor for MacOS once baseview supports it.
            #[cfg(not(target_os = "macos"))]
            window.set_mouse_cursor(cursor_icon);
        }

        // A temporary workaround for keyboard input not working sometimes in Windows.
        // See https://github.com/BillyDM/egui-baseview/issues/20
        #[cfg(feature = "windows_keyboard_workaround")]
        {
            #[cfg(target_os = "windows")]
            {
                if !full_output.platform_output.events.is_empty()
                    || full_output.platform_output.ime.is_some()
                {
                    window.focus();
                }
            }
        }
    }

    fn on_event(&mut self, _window: &mut Window, event: Event) -> EventStatus {
        match &event {
            baseview::Event::Mouse(event) => match event {
                baseview::MouseEvent::CursorMoved {
                    position,
                    modifiers,
                } => {
                    self.update_modifiers(modifiers);

                    let pos = to_points((position.x as f32, position.y as f32), self.scale.zoom);
                    self.pointer_pos_in_points = Some(pos);
                    self.egui_input.events.push(egui::Event::PointerMoved(pos));
                }
                baseview::MouseEvent::ButtonPressed { button, modifiers } => {
                    self.update_modifiers(modifiers);

                    if let Some(pos) = self.pointer_pos_in_points {
                        if let Some(button) = crate::translate::translate_mouse_button(*button) {
                            self.egui_input.events.push(egui::Event::PointerButton {
                                pos,
                                button,
                                pressed: true,
                                modifiers: self.egui_input.modifiers,
                            });
                        }
                    }
                }
                baseview::MouseEvent::ButtonReleased { button, modifiers } => {
                    self.update_modifiers(modifiers);

                    if let Some(pos) = self.pointer_pos_in_points {
                        if let Some(button) = crate::translate::translate_mouse_button(*button) {
                            self.egui_input.events.push(egui::Event::PointerButton {
                                pos,
                                button,
                                pressed: false,
                                modifiers: self.egui_input.modifiers,
                            });
                        }
                    }
                }
                baseview::MouseEvent::WheelScrolled {
                    delta: scroll_delta,
                    modifiers,
                } => {
                    self.update_modifiers(modifiers);

                    #[allow(unused_mut)]
                    let (unit, mut delta) = match scroll_delta {
                        baseview::ScrollDelta::Lines { x, y } => {
                            (egui::MouseWheelUnit::Line, egui::vec2(*x, *y))
                        }

                        baseview::ScrollDelta::Pixels { x, y } => (
                            egui::MouseWheelUnit::Point,
                            egui::vec2(*x, *y) / self.scale.pixels_per_point(),
                        ),
                    };

                    if cfg!(target_os = "macos") {
                        // This is still buggy in winit despite
                        // https://github.com/rust-windowing/winit/issues/1695 being closed
                        //
                        // TODO: See if this is an issue in baseview as well.
                        delta.x *= -1.0;
                    }

                    self.egui_input.events.push(egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers: self.egui_input.modifiers,
                    });
                }
                baseview::MouseEvent::CursorLeft => {
                    self.pointer_pos_in_points = None;
                    self.egui_input.events.push(egui::Event::PointerGone);
                }
                _ => {}
            },
            baseview::Event::Keyboard(event) => {
                use keyboard_types::Code;

                let pressed = event.state == keyboard_types::KeyState::Down;
                // NeoV8: a host can keep the release of a modifier to itself. On some systems the state is the one
                // before this event, so the modifier keys' own events still count below.
                self.update_modifiers(&event.modifiers);

                match event.code {
                    Code::ShiftLeft | Code::ShiftRight => self.egui_input.modifiers.shift = pressed,
                    Code::ControlLeft | Code::ControlRight => {
                        self.egui_input.modifiers.ctrl = pressed;

                        #[cfg(not(target_os = "macos"))]
                        {
                            self.egui_input.modifiers.command = pressed;
                        }
                    }
                    Code::AltLeft | Code::AltRight => self.egui_input.modifiers.alt = pressed,
                    Code::MetaLeft | Code::MetaRight => {
                        #[cfg(target_os = "macos")]
                        {
                            self.egui_input.modifiers.mac_cmd = pressed;
                            self.egui_input.modifiers.command = pressed;
                        }
                        // prevent `rustfmt` from breaking this
                    }
                    _ => (),
                }

                if let Some(key) = crate::translate::translate_virtual_key(&event.key) {
                    self.egui_input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: event.repeat,
                        modifiers: self.egui_input.modifiers,
                    });
                }

                if pressed {
                    // VirtualKeyCode::Paste etc in winit are broken/untrustworthy,
                    // so we detect these things manually:
                    //
                    // TODO: See if this is an issue in baseview as well.
                    if is_cut_command(self.egui_input.modifiers, event.code) {
                        self.egui_input.events.push(egui::Event::Cut);
                    } else if is_copy_command(self.egui_input.modifiers, event.code) {
                        self.egui_input.events.push(egui::Event::Copy);
                    } else if is_paste_command(self.egui_input.modifiers, event.code) {
                        if let Some(clipboard_ctx) = &mut self.clipboard_ctx {
                            match clipboard_ctx.get_contents() {
                                Ok(contents) => {
                                    self.egui_input.events.push(egui::Event::Text(contents))
                                }
                                Err(err) => {
                                    log::error!("Paste error: {}", err);
                                }
                            }
                        }
                    } else if let keyboard_types::Key::Character(written) = &event.key {
                        if !self.egui_input.modifiers.ctrl && !self.egui_input.modifiers.command {
                            self.egui_input
                                .events
                                .push(egui::Event::Text(written.clone()));
                        }
                    }
                }
            }
            baseview::Event::Window(event) => match event {
                baseview::WindowEvent::Resized(window_info) => {
                    self.scale.native = match self.scale_policy {
                        WindowScalePolicy::ScaleFactor(scale) => scale,
                        WindowScalePolicy::SystemScaleFactor => window_info.scale(),
                    } as f32;
                    // The next pass works out everything that depends on it
                    self.physical_size = window_info.physical_size();

                    // Schedule to repaint on the next frame.
                    self.repaint_after = Some(Instant::now());
                }
                baseview::WindowEvent::Focused => {
                    self.egui_input
                        .events
                        .push(egui::Event::WindowFocused(true));
                    self.egui_input
                        .viewports
                        .get_mut(&self.viewport_id)
                        .unwrap()
                        .focused = Some(true);
                }
                baseview::WindowEvent::Unfocused => {
                    self.egui_input
                        .events
                        .push(egui::Event::WindowFocused(false));
                    self.egui_input
                        .viewports
                        .get_mut(&self.viewport_id)
                        .unwrap()
                        .focused = Some(false);
                }
                baseview::WindowEvent::WillClose => {}
            },
        }

        EventStatus::Captured
    }
}

fn is_cut_command(modifiers: egui::Modifiers, keycode: keyboard_types::Code) -> bool {
    (modifiers.command && keycode == keyboard_types::Code::KeyX)
        || (cfg!(target_os = "windows")
            && modifiers.shift
            && keycode == keyboard_types::Code::Delete)
}

fn is_copy_command(modifiers: egui::Modifiers, keycode: keyboard_types::Code) -> bool {
    (modifiers.command && keycode == keyboard_types::Code::KeyC)
        || (cfg!(target_os = "windows")
            && modifiers.ctrl
            && keycode == keyboard_types::Code::Insert)
}

fn is_paste_command(modifiers: egui::Modifiers, keycode: keyboard_types::Code) -> bool {
    (modifiers.command && keycode == keyboard_types::Code::KeyV)
        || (cfg!(target_os = "windows")
            && modifiers.shift
            && keycode == keyboard_types::Code::Insert)
}

/// Calculate screen rectangle in logical size.
fn calculate_screen_rect(physical_size: PhySize, points_per_pixel: f32) -> Rect {
    let logical_size = (
        physical_size.width as f32 * points_per_pixel,
        physical_size.height as f32 * points_per_pixel,
    );
    Rect::from_min_size(Pos2::new(0f32, 0f32), vec2(logical_size.0, logical_size.1))
}

/// NeoV8: an application's "has anything I show changed?" test, stored in the egui context's temp data under
/// [`idle_check_id`]. With it, frames without input, repaint or change skip the egui pass entirely.
#[derive(Clone)]
pub struct IdleCheck(pub std::sync::Arc<dyn Fn() -> bool + Send + Sync>);

pub fn idle_check_id() -> egui::Id {
    egui::Id::new("egui_baseview_idle_check")
}

/// NeoV8: the width in egui points an application lays its interface out for, stored in the egui context's temp data
/// under [`design_width_id`]. The interface is then scaled as a whole to the window's width.
#[derive(Clone, Copy, Debug)]
pub struct DesignWidth(pub f32);

pub fn design_width_id() -> egui::Id {
    egui::Id::new("egui_baseview_design_width")
}

/// NeoV8: how the window is scaled, in the egui context's temp data under [`window_scale_id`] during each pass.
#[derive(Clone, Copy, Debug)]
pub struct WindowScale {
    /// Physical pixels per window point, 2 on a retina display
    pub native: f32,
    /// Window points per egui point
    pub zoom: f32,
}

impl WindowScale {
    fn pixels_per_point(&self) -> f32 {
        self.native * self.zoom
    }

    /// The pointer stays at the same place in the window, which is another place in the interface. Returns whether
    /// it moved there.
    fn set_zoom(&mut self, zoom: f32, pointer: &mut Option<Pos2>) -> bool {
        let old = std::mem::replace(&mut self.zoom, zoom);
        match pointer {
            Some(pos) if old != zoom => {
                *pos = to_points((pos.x * old, pos.y * old), zoom);
                true
            }
            _ => false,
        }
    }
}

pub fn window_scale_id() -> egui::Id {
    egui::Id::new("egui_baseview_window_scale")
}

fn egui_modifiers(modifiers: &Modifiers) -> egui::Modifiers {
    let ctrl = modifiers.contains(Modifiers::CONTROL);
    let mac_cmd = cfg!(target_os = "macos") && modifiers.contains(Modifiers::META);
    egui::Modifiers {
        alt: modifiers.contains(Modifiers::ALT),
        ctrl,
        shift: modifiers.contains(Modifiers::SHIFT),
        mac_cmd,
        command: if cfg!(target_os = "macos") { mac_cmd } else { ctrl },
    }
}

fn zoom(window_width_points: f32, design: Option<f32>) -> f32 {
    match design {
        Some(design) if window_width_points > 0.0 => window_width_points / design,
        _ => 1.0,
    }
}

fn to_points(pos: (f32, f32), zoom: f32) -> Pos2 {
    pos2(pos.0 / zoom, pos.1 / zoom)
}

/// What AppKit says about the window right now.
#[cfg(target_os = "macos")]
struct AppKitWindow {
    /// The view's size in window points
    size: (f64, f64),
    /// Physical pixels per window point
    native: f64,
    /// The size of the screen the window is on without menu bar and Dock, in window points
    usable_screen: Option<egui::Vec2>,
}

/// `None` while the view is not in a window.
#[cfg(target_os = "macos")]
fn appkit_window(window: &Window) -> Option<AppKitWindow> {
    use objc::{msg_send, runtime::Object, sel, sel_impl};
    use raw_window_handle::RawWindowHandle;

    #[repr(C)]
    struct NsRect {
        origin: [f64; 2],
        size: [f64; 2],
    }

    let RawWindowHandle::AppKit(handle) = window.raw_window_handle() else {
        return None;
    };
    let view = handle.ns_view as *mut Object;
    if view.is_null() {
        return None;
    }
    // SAFETY: baseview's view is alive during its own frame callback, which runs on the main thread. The window and
    // the screen can be nil, and nothing is sent to those.
    unsafe {
        let ns_window: *mut Object = msg_send![view, window];
        if ns_window.is_null() {
            return None;
        }
        let bounds: NsRect = msg_send![view, bounds];
        let native: f64 = msg_send![ns_window, backingScaleFactor];
        let screen: *mut Object = msg_send![ns_window, screen];
        let usable_screen = (!screen.is_null()).then(|| {
            let frame: NsRect = msg_send![screen, visibleFrame];
            vec2(frame.size[0] as f32, frame.size[1] as f32)
        });
        Some(AppKitWindow { size: (bounds.size[0], bounds.size[1]), native, usable_screen })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zoom_follows_the_window_width() {
        assert_eq!(zoom(2800.0, Some(1400.0)), 2.0);
        assert_eq!(zoom(840.0, Some(1400.0)), 0.6);
        assert_eq!(zoom(1400.0, Some(1400.0)), 1.0);
        assert_eq!(zoom(900.0, None), 1.0);
        // a window without a size yet
        assert_eq!(zoom(0.0, Some(1400.0)), 1.0);
    }

    #[test]
    fn pointer_positions_follow_the_zoom() {
        assert_eq!(to_points((2800.0, 100.0), 2.0), pos2(1400.0, 50.0));
        let p = to_points((840.0, 60.0), 0.6);
        assert!((p - pos2(1400.0, 100.0)).length() < 0.001, "{p:?}");
    }

    #[test]
    fn the_command_key_survives_pointer_events() {
        let m = egui_modifiers(&(Modifiers::META | Modifiers::SHIFT));
        assert_eq!((m.command, m.mac_cmd, m.ctrl, m.shift), (cfg!(target_os = "macos"), cfg!(target_os = "macos"), false, true));
        let m = egui_modifiers(&Modifiers::CONTROL);
        assert_eq!((m.command, m.mac_cmd, m.ctrl), (!cfg!(target_os = "macos"), false, true));
    }

    #[test]
    fn zoom_keys_are_translated() {
        use crate::translate::translate_virtual_key;
        let key = |s: &str| translate_virtual_key(&keyboard_types::Key::Character(s.into()));
        assert_eq!([key("+"), key("="), key("-")], [Some(egui::Key::Plus), Some(egui::Key::Equals), Some(egui::Key::Minus)]);
    }

    #[test]
    fn a_resting_pointer_keeps_its_place_in_the_window() {
        let mut scale = WindowScale { native: 2.0, zoom: 1.0 };
        let mut pointer = Some(pos2(1400.0, 700.0));
        assert!(scale.set_zoom(2.0, &mut pointer));
        assert_eq!((scale.zoom, pointer), (2.0, Some(pos2(700.0, 350.0))));
        assert!(!scale.set_zoom(2.0, &mut pointer));
        assert!(!scale.set_zoom(1.0, &mut None));
    }
}
