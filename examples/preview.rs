#[cfg(not(windows))]
fn main() {
    eprintln!("This preview runner uses the Windows EGL libraries");
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    use std::ffi::{CStr, c_char, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;

    use glow::HasContext;
    use rust_liquid_glass::glass::{Frame, Layout, Tabs};
    use rust_liquid_glass::renderer::Renderer;

    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(path: *const u16, file: Handle, flags: u32) -> Handle;
        fn GetProcAddress(module: Handle, name: *const c_char) -> *const c_void;
    }

    let mut args = std::env::args_os().skip(1);
    let dir = std::path::PathBuf::from(
        args.next()
            .ok_or("Pass a directory containing libEGL.dll")?,
    );
    let out = std::path::PathBuf::from(args.next().ok_or("Pass an output directory")?);
    let flags: Vec<_> = args.collect();
    let clear = flags.iter().any(|flag| flag == "--clear");
    let soft_light = flags.iter().any(|flag| flag == "--soft-light");
    let skip_shading = flags.iter().any(|flag| flag == "--skip-shading");
    let motion = flags.iter().any(|flag| flag == "--motion");
    let immersive_light = flags.iter().any(|flag| flag == "--immersive-light");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let path: Vec<u16> = dir
        .join("libEGL.dll")
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();

    // SAFETY: all EGL entry points use their declared ABI. The module and display
    // stay alive until process exit. The pbuffer stays current through Renderer drop.
    unsafe {
        let egl = LoadLibraryExW(path.as_ptr(), null_mut(), 0x0000_1100);
        if egl.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        macro_rules! function {
            ($name:literal, $($arg:ty),* => $ret:ty) => {{
                let name = concat!($name, "\0").as_ptr().cast();
                let address = GetProcAddress(egl, name);
                if address.is_null() { return Err(format!("Missing {}", $name)); }
                std::mem::transmute::<*const c_void, unsafe extern "system" fn($($arg),*) -> $ret>(address)
            }};
        }
        let get_display = function!("eglGetDisplay", Handle => Handle);
        let initialize = function!("eglInitialize", Handle, *mut i32, *mut i32 => u32);
        let choose =
            function!("eglChooseConfig", Handle, *const i32, *mut Handle, i32, *mut i32 => u32);
        let create = function!("eglCreateContext", Handle, Handle, Handle, *const i32 => Handle);
        let create_surface =
            function!("eglCreatePbufferSurface", Handle, Handle, *const i32 => Handle);
        let current = function!("eglMakeCurrent", Handle, Handle, Handle, Handle => u32);
        let load = function!("eglGetProcAddress", *const c_char => *const c_void);
        let display = get_display(null_mut());
        if display.is_null() || initialize(display, null_mut(), null_mut()) == 0 {
            return Err("EGL initialization failed".into());
        }

        const WIDTH: i32 = 540;
        const HEIGHT: i32 = 960;
        const NONE: i32 = 0x3038;
        let mut config = null_mut();
        let mut count = 0;
        let attributes = [
            0x3033, 1, 0x3040, 0x40, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, NONE,
        ];
        if choose(display, attributes.as_ptr(), &mut config, 1, &mut count) == 0 || count == 0 {
            return Err("No RGBA OpenGL ES 3 pbuffer configuration".into());
        }
        let context = create(display, config, null_mut(), [0x3098, 3, NONE].as_ptr());
        let surface = create_surface(
            display,
            config,
            [0x3057, WIDTH, 0x3056, HEIGHT, NONE].as_ptr(),
        );
        if context.is_null()
            || surface.is_null()
            || current(display, surface, surface, context) == 0
        {
            return Err("Cannot make pbuffer current".into());
        }
        let get = |name: &CStr| load(name.as_ptr());
        let gl = glow::Context::from_loader_function_cstr(get);
        println!("{}", gl.get_parameter_string(glow::RENDERER));
        let mut renderer = Renderer::with_material(
            glow::Context::from_loader_function_cstr(get),
            clear,
            soft_light,
            skip_shading,
        )?;
        renderer.set_immersive_light(immersive_light);
        let mut layout = Layout::new(WIDTH as u32, HEIGHT as u32, 1.5, HEIGHT as f32, 4, false);
        let mut tabs = Tabs::new(0);
        let mut resting = Vec::new();

        let fixture = include_str!("../src/glass/fixtures/compose-motion.csv");
        let motion_frame = |case: &str, target_ns: u64| -> Result<Frame, String> {
            let mut touch_x = None;
            let columns = fixture
                .lines()
                .skip(1)
                .map(|line| line.split(',').collect::<Vec<_>>())
                .filter(|row| row[0] == case)
                .find(|row| {
                    if matches!(row[3], "down" | "move") {
                        touch_x = row[4].parse::<f32>().ok();
                    }
                    row[2].parse::<u64>().ok() == Some(target_ns)
                })
                .ok_or_else(|| format!("Missing {case} at {target_ns} ns"))?;
            let value = |i: usize| columns[i].parse::<f32>().map_err(|err| err.to_string());
            Ok(Frame {
                index: value(5)?,
                press: value(6)?,
                scale_x: value(7)?,
                scale_y: value(8)?,
                panel_offset_dp: value(9)?,
                lighting: value(10)?,
                // The trace used a 400 dp viewport. Remap its tab area to the preview.
                light_origin: touch_x.map(|x| [60.0 + (x - 40.0) * 420.0 / 320.0, 552.0]),
            })
        };
        let mut scenes: Vec<_> = [
            "rest",
            "drag",
            "scroll",
            "dark",
            "flick-right",
            "flick-left",
            "release",
            "dark-edge",
        ]
        .into_iter()
        .map(|name| (name.to_owned(), None))
        .collect();
        if motion {
            let frames = fixture.lines().skip(1).filter_map(|line| {
                let mut columns = line.split(',');
                let case = columns.next()?;
                if !matches!(case, "right-60" | "left-60") {
                    return None;
                }
                let timestamp = columns.nth(1)?.parse::<u64>().ok()?;
                Some((format!("{case}-{timestamp:09}"), Some((case, timestamp))))
            });
            scenes.extend(frames);
        }
        for (name, motion_sample) in &scenes {
            let name = name.as_str();
            if name == "drag" {
                assert!(tabs.down(layout, 1, 87.0, layout.center_y));
                assert!(tabs.drag(layout, 1, 320.0, layout.center_y));
                for _ in 0..10 {
                    tabs.step(1.0 / 120.0);
                }
            }
            let scroll = if name == "scroll" { 121.0 } else { 19.0 };
            layout.dark = matches!(name, "dark" | "dark-edge");
            let sample = motion_sample.or(match name {
                "flick-right" | "dark-edge" => Some(("right-60", 250_000_000)),
                "flick-left" => Some(("left-60", 250_000_000)),
                "release" => Some(("right-60", 316_666_666)),
                _ => None,
            });
            let frame = if let Some((case, time)) = sample {
                motion_frame(case, time)?
            } else {
                tabs.frame()
            };
            let read_pixels = || {
                let mut rgba = vec![0; (WIDTH * HEIGHT * 4) as usize];
                gl.read_pixels(
                    0,
                    0,
                    WIDTH,
                    HEIGHT,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut rgba)),
                );
                if gl.get_error() != glow::NO_ERROR || rgba.iter().all(|&v| v == 0) {
                    return Err(format!("No GLES output for {name}"));
                }
                Ok(rgba)
            };
            let partial = if name == "drag" || name == "scroll" {
                renderer.redraw_glass_band(layout, frame, scroll)?;
                Some(read_pixels()?)
            } else {
                None
            };
            renderer.draw(layout, frame, scroll)?;
            let rgba = read_pixels()?;
            if partial.is_some_and(|image| image != rgba) {
                return Err(format!(
                    "Partial redraw differs from full redraw for {name}"
                ));
            }
            if name == "rest" {
                resting.clone_from(&rgba);
            }
            if name == "drag" {
                let row_bytes = WIDTH as usize * 4;
                let outside = row_bytes * 190;
                if rgba == resting
                    || rgba[..outside] != resting[..outside]
                    || rgba[rgba.len() - outside..] != resting[resting.len() - outside..]
                {
                    return Err("Drag preview should change only the bar region".into());
                }
            }
            let mut ppm = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
            let (rows, _) = rgba.as_chunks::<{ (WIDTH * 4) as usize }>();
            for row in rows.iter().rev() {
                let (pixels, _) = row.as_chunks::<4>();
                for pixel in pixels {
                    ppm.extend_from_slice(&pixel[..3]);
                }
            }
            std::fs::write(out.join(format!("{name}.ppm")), ppm).map_err(|e| e.to_string())?;
            println!("Rendered {name}");
        }
        drop(renderer);
    }
    Ok(())
}
