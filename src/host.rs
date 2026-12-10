use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteBuffer, JClass};
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{Env, EnvUnowned};

use crate::android::load_gl;
use crate::glass::{Layout, Tabs};
use crate::renderer::Renderer;

struct Host {
    renderer: Renderer,
    tabs: Tabs,
    layout: Option<Layout>,
}

#[derive(Debug)]
struct HostError(String);

impl std::fmt::Display for HostError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for HostError {}

impl From<jni::errors::Error> for HostError {
    fn from(error: jni::errors::Error) -> Self {
        Self(error.to_string())
    }
}

type Result<T> = std::result::Result<T, HostError>;

// Java holds this handle on its GL thread until that thread stops or the
// context changes. JNI calls do not re-enter or retain the borrowed host.
fn with_host<T>(handle: jlong, f: impl FnOnce(&mut Host) -> T) -> Result<T> {
    if handle == 0 {
        return Err(HostError("Null glass renderer".into()));
    }
    // SAFETY: private JNI methods receive their handle from nativeCreate.
    Ok(f(unsafe { &mut *(handle as *mut Host) }))
}

fn with_pixels<T>(
    env: &Env,
    buffer: &JByteBuffer,
    f: impl FnOnce(&[u8]) -> std::result::Result<T, String>,
) -> Result<T> {
    let address = env.get_direct_buffer_address(buffer)?;
    let capacity = env.get_direct_buffer_capacity(buffer)?;
    // SAFETY: Java owns the direct buffer, and the caller serializes writes with upload.
    f(unsafe { std::slice::from_raw_parts(address, capacity) }).map_err(HostError)
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeCreate(
    mut env: EnvUnowned,
    _: JClass,
) -> jlong {
    env.with_env(|_| -> Result<_> {
        // SAFETY: called from GLSurfaceView.Renderer with its GLES 3 context current.
        let renderer =
            unsafe { Renderer::for_host(glow::Context::from_loader_function_cstr(load_gl)) }
                .map_err(HostError)?;
        Ok(Box::into_raw(Box::new(Host {
            renderer,
            tabs: Tabs::with_responsive_motion(0, true),
            layout: None,
        })) as jlong)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeDispose(
    _: EnvUnowned,
    _: JClass,
    handle: jlong,
) {
    if handle != 0 {
        // SAFETY: Java relinquishes the unique handle after the old context was destroyed.
        let mut host = unsafe { Box::from_raw(handle as *mut Host) };
        host.renderer.context_lost();
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeBackdrop(
    mut env: EnvUnowned,
    _: JClass,
    handle: jlong,
    width: jint,
    height: jint,
    pixels: JByteBuffer,
) {
    env.with_env(|env| {
        with_host(handle, |host| {
            with_pixels(env, &pixels, |pixels| {
                host.renderer.set_backdrop_rgba(width, height, pixels)
            })
        })?
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeTabs(
    mut env: EnvUnowned,
    _: JClass,
    handle: jlong,
    count: jint,
    selected: jint,
    width: jint,
    height: jint,
    pixels: JByteBuffer,
) {
    env.with_env(|env| {
        with_host(handle, |host| {
            with_pixels(env, &pixels, |pixels| {
                host.renderer
                    .set_tab_masks(count as usize, width, height, pixels)?;
                host.tabs = Tabs::with_responsive_motion(selected as usize, true);
                host.layout = None;
                Ok(())
            })
        })?
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeFrame(
    mut env: EnvUnowned,
    _: JClass,
    handle: jlong,
    width: jint,
    height: jint,
    density: jfloat,
    count: jint,
    rtl: jboolean,
    dark: jboolean,
    tint: jfloat,
    blur: jfloat,
    immersive_light: jboolean,
    timestamp_ns: jlong,
) -> jboolean {
    env.with_env(|_| -> Result<_> {
        with_host(handle, |host| {
            let mut layout = Layout::new(
                width as u32,
                height as u32,
                density,
                height as f32,
                count as usize,
                rtl,
            );
            layout.center_y = layout.height * 0.5;
            layout.dark = dark;
            host.layout = Some(layout);
            host.renderer.set_material(tint, blur).map_err(HostError)?;
            host.renderer.set_immersive_light(immersive_light);
            let animating = host
                .tabs
                .step_at(timestamp_ns as u64, timestamp_ns / 1_000_000);
            host.renderer
                .draw(layout, host.tabs.frame(), 0.0)
                .map_err(HostError)?;
            Ok(animating)
        })?
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeSelect(
    mut env: EnvUnowned,
    _: JClass,
    handle: jlong,
    selected: jint,
) {
    env.with_env(|_| {
        with_host(handle, |host| {
            if let Some(layout) = host.layout {
                host.tabs.release();
                host.tabs.select(layout, selected as usize);
            } else {
                host.tabs = Tabs::with_responsive_motion(selected as usize, true);
            }
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_rustliquidglass_host_LiquidGlassView_nativeTouch(
    mut env: EnvUnowned,
    _: JClass,
    handle: jlong,
    action: jint,
    id: jint,
    next_id: jint,
    x: jfloat,
    y: jfloat,
    timestamp_ms: jlong,
) -> jint {
    env.with_env(|_| {
        with_host(handle, |host| {
            let Some(layout) = host.layout else {
                return -1;
            };
            host.tabs.set_sample_time(timestamp_ms);
            match action {
                0 => {
                    host.tabs.down(layout, id, x, y);
                }
                1 => {
                    return host
                        .tabs
                        .up(layout, id, x)
                        .map_or(-1, |index| index as jint);
                }
                2 => {
                    host.tabs.drag(layout, id, x, y);
                }
                3 => {
                    host.tabs.release();
                    return host.tabs.selected() as jint;
                }
                6 => {
                    if !host.tabs.hand_off(id, next_id, x, y) {
                        host.tabs.release();
                        host.tabs.down(layout, next_id, x, y);
                    }
                }
                _ => {}
            }
            -1
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
