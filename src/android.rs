use std::cell::Cell;
use std::ffi::{CStr, c_char, c_long, c_void};
use std::ptr::null_mut;
use std::sync::OnceLock;
#[cfg(target_pointer_width = "32")]
use std::time::Instant;
use std::time::{SystemTime, UNIX_EPOCH};

use android_activity::input::{InputEvent, MotionAction, MotionEvent};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use jni::{JValue, JavaVM, jni_sig, jni_str, objects::JObject};

use crate::glass::{Frame, Layout, Tabs};
use crate::renderer::{Renderer, glass_band};

type Egl = *mut c_void;
type SetDamageRegion = unsafe extern "C" fn(Egl, Egl, *mut i32, i32) -> u32;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(display: Egl) -> Egl;
    fn eglInitialize(display: Egl, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(
        display: Egl,
        attrs: *const i32,
        config: *mut Egl,
        size: i32,
        count: *mut i32,
    ) -> u32;
    fn eglCreateContext(display: Egl, config: Egl, shared: Egl, attrs: *const i32) -> Egl;
    fn eglCreateWindowSurface(display: Egl, config: Egl, window: Egl, attrs: *const i32) -> Egl;
    fn eglMakeCurrent(display: Egl, draw: Egl, read: Egl, context: Egl) -> u32;
    fn eglSwapInterval(display: Egl, interval: i32) -> u32;
    fn eglSwapBuffers(display: Egl, surface: Egl) -> u32;
    fn eglDestroyContext(display: Egl, context: Egl) -> u32;
    fn eglDestroySurface(display: Egl, surface: Egl) -> u32;
    fn eglTerminate(display: Egl) -> u32;
    fn eglGetError() -> i32;
    fn eglGetProcAddress(name: *const c_char) -> *const c_void;
    fn eglGetConfigAttrib(display: Egl, config: Egl, attribute: i32, value: *mut i32) -> u32;
    fn eglQueryString(display: Egl, name: i32) -> *const c_char;
    fn eglQuerySurface(display: Egl, surface: Egl, attribute: i32, value: *mut i32) -> u32;
}

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_setBuffersGeometry(window: Egl, width: i32, height: i32, format: i32) -> i32;
    fn AChoreographer_getInstance() -> *mut c_void;
    fn AChoreographer_postFrameCallback(
        choreographer: *mut c_void,
        callback: extern "C" fn(c_long, *mut c_void),
        data: *mut c_void,
    );
}

thread_local! {
    static DISPLAY_FRAME: Cell<Option<u64>> = const { Cell::new(None) };
    #[cfg(target_pointer_width = "32")]
    static FRAME_EPOCH: Instant = Instant::now();
}

extern "C" fn on_display_frame(time: c_long, _: *mut c_void) {
    #[cfg(target_pointer_width = "64")]
    let time_ns = time as u64;
    // The API 24 callback's long timestamp wraps on 32-bit Android.
    #[cfg(target_pointer_width = "32")]
    let time_ns = {
        let _ = time;
        FRAME_EPOCH.with(|epoch| epoch.elapsed().as_nanos() as u64)
    };
    DISPLAY_FRAME.set(Some(time_ns));
}

fn wall_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

struct NativeLogger(android_logger::AndroidLogger);

impl log::Log for NativeLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        self.0.enabled(metadata)
    }

    fn log(&self, record: &log::Record<'_>) {
        // android-activity 0.6.1 labels successful looper callbacks as errors.
        if record.target() == "android_activity::activity_impl"
            && record.args().as_str()
                == Some("Spurious ALOOPER_POLL_CALLBACK from ALooper_pollOnce() (ignored)")
        {
            return;
        }
        self.0.log(record);
    }

    fn flush(&self) {
        self.0.flush();
    }
}

fn egl_error(operation: &str) -> String {
    // SAFETY: eglGetError only reads the calling thread's EGL error state.
    format!("{operation} failed: EGL 0x{:04x}", unsafe { eglGetError() })
}

#[derive(Clone, Copy)]
struct Experiments {
    partial: bool,
    clear: bool,
    soft_light: bool,
    skip_shading: bool,
    responsive: bool,
}

impl Default for Experiments {
    fn default() -> Self {
        Self {
            partial: true,
            clear: true,
            soft_light: true,
            skip_shading: true,
            responsive: true,
        }
    }
}

impl Experiments {
    fn from_activity(app: &AndroidApp) -> Self {
        // SAFETY: AndroidApp exposes the live VM and the Activity's global reference.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let result: jni::errors::Result<Self> = vm.attach_current_thread(|env| {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
            let intent = env
                .call_method(
                    &activity,
                    jni_str!("getIntent"),
                    jni_sig!("()Landroid/content/Intent;"),
                    &[],
                )?
                .l()?;
            let defaults = Self::default();
            let mut flag = |name, default| {
                let name = env.new_string(name)?;
                env.call_method(
                    &intent,
                    jni_str!("getBooleanExtra"),
                    jni_sig!("(Ljava/lang/String;Z)Z"),
                    &[JValue::Object(&name), JValue::Bool(default)],
                )?
                .z()
            };
            Ok(Self {
                partial: flag("glass_partial", defaults.partial)?,
                clear: flag("glass_clear", defaults.clear)?,
                soft_light: flag("glass_soft_light", defaults.soft_light)?,
                skip_shading: flag("glass_skip_shading", defaults.skip_shading)?,
                responsive: flag("glass_responsive", defaults.responsive)?,
            })
        });
        result.unwrap_or_else(|error| {
            log::warn!("Cannot read experiment flags: {error}");
            Self::default()
        })
    }
}

struct Surface {
    // Destroy GL resources while the EGL context is still current.
    renderer: Option<Renderer>,
    display: Egl,
    context: Egl,
    surface: Egl,
    damage_region: Option<SetDamageRegion>,
    backdrop: Option<(Layout, f32)>,
    // The entire glass band is repaired every time. Only buffers presented
    // since the last backdrop change can preserve the area outside the band.
    stable_presents: i32,
    reported_partial: bool,
}

impl Surface {
    unsafe fn new(window: Egl, experiments: Experiments) -> Result<Self, String> {
        // SAFETY: NativeActivity owns a live ANativeWindow throughout this call.
        unsafe {
            let display = eglGetDisplay(null_mut());
            if display.is_null() || eglInitialize(display, null_mut(), null_mut()) == 0 {
                return Err(egl_error("eglInitialize"));
            }
            let mut result = Self {
                renderer: None,
                display,
                context: null_mut(),
                surface: null_mut(),
                damage_region: None,
                backdrop: None,
                stable_presents: 0,
                reported_partial: false,
            };
            const NONE: i32 = 0x3038;
            const NATIVE_VISUAL_ID: i32 = 0x302e;
            let attrs = [
                0x3033, 4, // EGL_SURFACE_TYPE, EGL_WINDOW_BIT
                0x3040, 0x40, // EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT
                0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, // RGBA
                0x3032, 0, // EGL_SAMPLE_BUFFERS
                NONE,
            ];
            let mut config = null_mut();
            let mut count = 0;
            if eglChooseConfig(display, attrs.as_ptr(), &mut config, 1, &mut count) == 0
                || count == 0
            {
                return Err(egl_error("eglChooseConfig"));
            }
            let mut format = 0;
            if eglGetConfigAttrib(display, config, NATIVE_VISUAL_ID, &mut format) == 0 {
                return Err(egl_error("eglGetConfigAttrib"));
            }
            if ANativeWindow_setBuffersGeometry(window, 0, 0, format) < 0 {
                return Err("Cannot configure Android window pixel format".into());
            }
            result.context =
                eglCreateContext(display, config, null_mut(), [0x3098, 3, NONE].as_ptr());
            if result.context.is_null() {
                return Err(egl_error("eglCreateContext"));
            }
            result.surface = eglCreateWindowSurface(display, config, window, std::ptr::null());
            if result.surface.is_null() {
                return Err(egl_error("eglCreateWindowSurface"));
            }
            if eglMakeCurrent(display, result.surface, result.surface, result.context) == 0 {
                return Err(egl_error("eglMakeCurrent"));
            }
            if eglSwapInterval(display, 1) == 0 {
                log::warn!("{}", egl_error("eglSwapInterval"));
            }
            let gl = glow::Context::from_loader_function_cstr(load_gl);
            result.renderer = Some(Renderer::with_material(
                gl,
                experiments.clear,
                experiments.soft_light,
                experiments.skip_shading,
            )?);
            if experiments.partial {
                const EGL_EXTENSIONS: i32 = 0x3055;
                let extensions = eglQueryString(display, EGL_EXTENSIONS);
                if !extensions.is_null()
                    && CStr::from_ptr(extensions)
                        .to_bytes()
                        .split(|byte| *byte == b' ')
                        .any(|name| name == b"EGL_KHR_partial_update")
                {
                    let address = eglGetProcAddress(c"eglSetDamageRegionKHR".as_ptr());
                    if !address.is_null() {
                        result.damage_region = Some(std::mem::transmute::<
                            *const c_void,
                            SetDamageRegion,
                        >(address));
                    }
                }
            }
            log::info!(
                "glass_clear={} glass_partial={} glass_soft_light={} glass_skip_shading={} glass_responsive={} egl_partial_available={}",
                experiments.clear,
                experiments.partial,
                experiments.soft_light,
                experiments.skip_shading,
                experiments.responsive,
                result.damage_region.is_some()
            );
            Ok(result)
        }
    }

    fn invalidate_backdrop(&mut self) {
        self.backdrop = None;
        self.stable_presents = 0;
    }

    fn use_glass_band(&mut self, layout: Layout) -> bool {
        let Some(set_damage_region) = self.damage_region else {
            return false;
        };
        if self.stable_presents == 0 {
            return false;
        }
        const EGL_BUFFER_AGE_KHR: i32 = 0x313d;
        let mut age = 0;
        // SAFETY: the EGL window surface is current on the owning thread.
        unsafe {
            if eglQuerySurface(self.display, self.surface, EGL_BUFFER_AGE_KHR, &mut age) == 0 {
                log::warn!("{}", egl_error("eglQuerySurface(EGL_BUFFER_AGE_KHR)"));
                self.damage_region = None;
                return false;
            }
            if age <= 0 || age > self.stable_presents {
                return false;
            }
            let mut band = glass_band(layout);
            if set_damage_region(self.display, self.surface, band.as_mut_ptr(), 1) == 0 {
                log::warn!("{}", egl_error("eglSetDamageRegionKHR"));
                self.damage_region = None;
                return false;
            }
        }
        if !self.reported_partial {
            log::info!(
                "Partial redraw active: buffer age={age}, band={:?}",
                glass_band(layout)
            );
            self.reported_partial = true;
        }
        true
    }

    fn draw(&mut self, layout: Layout, frame: Frame, scroll: f32) -> Result<(), String> {
        if self.backdrop != Some((layout, scroll)) {
            self.invalidate_backdrop();
        }
        let partial = self.use_glass_band(layout);
        let renderer = self
            .renderer
            .as_mut()
            .expect("renderer created with surface");
        if partial {
            renderer.redraw_glass_band(layout, frame, scroll)?;
        } else {
            renderer.draw(layout, frame, scroll)?;
        }
        // SAFETY: the window surface and display remain valid until TerminateWindow.
        if unsafe { eglSwapBuffers(self.display, self.surface) } == 0 {
            return Err(egl_error("eglSwapBuffers"));
        }
        self.backdrop = Some((layout, scroll));
        self.stable_presents = self.stable_presents.saturating_add(1);
        Ok(())
    }
}

pub(crate) fn load_gl(name: &CStr) -> *const c_void {
    // SAFETY: EGL reads a valid NUL-terminated symbol and owns the driver dispatch.
    unsafe { eglGetProcAddress(name.as_ptr()) }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.renderer.take();
        // SAFETY: these EGL resources are owned by the current lifecycle thread.
        unsafe {
            eglMakeCurrent(self.display, null_mut(), null_mut(), null_mut());
            if !self.surface.is_null() {
                eglDestroySurface(self.display, self.surface);
            }
            if !self.context.is_null() {
                eglDestroyContext(self.display, self.context);
            }
            eglTerminate(self.display);
        }
    }
}

struct Demo {
    tabs: Tabs,
    scroll: f32,
    scrolling: Option<(i32, f32)>,
    dirty: bool,
}

impl Demo {
    fn touch(&mut self, layout: Layout, event: &MotionEvent<'_>) -> bool {
        self.tabs.set_sample_time(wall_time_ms());
        let index = event.pointer_index();
        match event.action() {
            MotionAction::Down => {
                let p = event.pointer_at_index(index);
                let id = p.pointer_id();
                if !self.tabs.down(layout, id, p.x(), p.y()) {
                    self.scrolling = Some((id, p.y()));
                }
                self.dirty = true;
            }
            MotionAction::Move => {
                for p in event.pointers() {
                    let id = p.pointer_id();
                    if self.tabs.drag(layout, id, p.x(), p.y()) {
                        self.dirty = true;
                    }
                    if let Some((scroll_id, previous_y)) = self.scrolling
                        && scroll_id == id
                    {
                        let period = 2.0 * layout.height / layout.density;
                        self.scroll =
                            (self.scroll + (previous_y - p.y()) / layout.density) % period;
                        self.scrolling = Some((id, p.y()));
                        self.dirty = true;
                    }
                }
            }
            MotionAction::Up | MotionAction::PointerUp => {
                let p = event.pointer_at_index(index);
                let id = p.pointer_id();
                let continued = event.action() == MotionAction::PointerUp
                    && event
                        .pointers()
                        .find(|other| other.pointer_id() != id)
                        .is_some_and(|other| {
                            self.tabs
                                .hand_off(id, other.pointer_id(), other.x(), other.y())
                        });
                if !continued && let Some(tab) = self.tabs.up(layout, id, p.x()) {
                    log::info!("tab_selected={tab}");
                    self.dirty = true;
                }
                if self.scrolling.is_some_and(|(scroll_id, _)| scroll_id == id) {
                    self.scrolling = None;
                }
            }
            MotionAction::Cancel => {
                self.cancel();
            }
            MotionAction::PointerDown => {}
            _ => return false,
        }
        true
    }

    fn cancel(&mut self) {
        self.tabs.release();
        self.scrolling = None;
        self.dirty = true;
    }
}

fn layout(app: &AndroidApp) -> Option<Layout> {
    let window = app.native_window()?;
    let width = u32::try_from(window.width()).ok()?.max(1);
    let height = u32::try_from(window.height()).ok()?.max(1);
    let config = app.config();
    let density = config.density().unwrap_or(160) as f32 / 160.0;
    let rtl = matches!(
        config.layout_direction(),
        android_activity::ndk::configuration::LayoutDir::Rtl
    );
    let bottom = app.content_rect().bottom;
    let bottom = if bottom > 0 {
        bottom as f32
    } else {
        height as f32
    };
    let mut layout = Layout::new(width, height, density, bottom, 4, rtl);
    layout.dark = matches!(
        config.ui_mode_night(),
        android_activity::ndk::configuration::UiModeNight::Yes
    );
    Some(layout)
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    static LOGGER: OnceLock<NativeLogger> = OnceLock::new();
    let logger = LOGGER.get_or_init(|| {
        NativeLogger(android_logger::AndroidLogger::new(
            android_logger::Config::default()
                .with_tag("RustLiquidGlass")
                .with_max_level(log::LevelFilter::Info),
        ))
    });
    if log::set_logger(logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let experiments = Experiments::from_activity(&app);
    let mut surface = None;
    let mut demo = Demo {
        tabs: Tabs::with_responsive_motion(0, experiments.responsive),
        scroll: 0.0,
        scrolling: None,
        dirty: true,
    };
    let mut quit = false;
    let mut focused = false;
    let mut animate = false;
    // SAFETY: android_main runs on the NativeActivity thread with a prepared looper.
    let choreographer = unsafe { AChoreographer_getInstance() };
    assert!(!choreographer.is_null());
    let mut frame_requested = false;
    while !quit {
        app.poll_events(None, |event| {
            if let PollEvent::Main(event) = event {
                match event {
                    MainEvent::InitWindow { .. } => {
                        surface.take();
                        if let Some(window) = app.native_window() {
                            // SAFETY: Android supplies a retained native window for InitWindow.
                            match unsafe { Surface::new(window.ptr().as_ptr().cast(), experiments) }
                            {
                                Ok(value) => {
                                    surface = Some(value);
                                    log::info!("GLES surface initialized");
                                }
                                Err(error) => log::error!("{error}"),
                            }
                        }
                        demo.dirty = true;
                    }
                    MainEvent::TerminateWindow { .. } => {
                        surface.take();
                    }
                    MainEvent::WindowResized { .. }
                    | MainEvent::RedrawNeeded { .. }
                    | MainEvent::ContentRectChanged { .. }
                    | MainEvent::ConfigChanged { .. } => {
                        if let Some(window) = surface.as_mut() {
                            window.invalidate_backdrop();
                        }
                        demo.dirty = true;
                    }
                    MainEvent::GainedFocus => {
                        focused = true;
                        if let Some(window) = surface.as_mut() {
                            window.invalidate_backdrop();
                        }
                        demo.dirty = true;
                    }
                    MainEvent::LostFocus | MainEvent::Pause => {
                        focused = false;
                        demo.cancel();
                    }
                    MainEvent::Destroy => quit = true,
                    _ => {}
                }
            }
        });
        if quit {
            break;
        }

        let frame = DISPLAY_FRAME.take();
        if frame.is_some() {
            frame_requested = false;
        }
        let Some(layout) = layout(&app) else {
            continue;
        };
        if let Ok(mut input) = app.input_events_iter() {
            while input.next(|event| {
                if let InputEvent::MotionEvent(event) = event
                    && demo.touch(layout, event)
                {
                    return InputStatus::Handled;
                }
                InputStatus::Unhandled
            }) {}
        }
        if let Some(window) = surface.as_mut()
            && let Some(time_ns) = frame
        {
            animate = focused && demo.tabs.step_at(time_ns, wall_time_ms());
            if demo.dirty || animate {
                demo.dirty = false;
                let result = window.draw(layout, demo.tabs.frame(), demo.scroll);
                if let Err(error) = result {
                    log::error!("{error}");
                    surface.take();
                }
            }
        }
        if !frame_requested && surface.is_some() && (demo.dirty || (focused && animate)) {
            // SAFETY: the callback runs on this looper and uses no borrowed data.
            unsafe {
                AChoreographer_postFrameCallback(choreographer, on_display_frame, null_mut())
            };
            frame_requested = true;
        }
    }
}
