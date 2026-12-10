use crate::glass::{Frame, Layout};
use glow::HasContext;
use std::io::Cursor;

struct Program {
    id: glow::Program,
    uniforms: Vec<Option<glow::UniformLocation>>,
}

impl Program {
    unsafe fn new(gl: &glow::Context, fragment: &str, names: &[&str]) -> Result<Self, String> {
        // SAFETY: the caller owns the current GLES context on this thread.
        unsafe {
            let vertex = compile(gl, glow::VERTEX_SHADER, include_str!("quad.vert"))?;
            let fragment = match compile(gl, glow::FRAGMENT_SHADER, fragment) {
                Ok(shader) => shader,
                Err(error) => {
                    gl.delete_shader(vertex);
                    return Err(error);
                }
            };
            let id = gl.create_program();
            let result = id.and_then(|id| {
                gl.attach_shader(id, vertex);
                gl.attach_shader(id, fragment);
                gl.link_program(id);
                if gl.get_program_link_status(id) {
                    let uniforms = names
                        .iter()
                        .map(|name| gl.get_uniform_location(id, name))
                        .collect();
                    Ok(Self { id, uniforms })
                } else {
                    let error = gl.get_program_info_log(id);
                    gl.delete_program(id);
                    Err(error)
                }
            });
            gl.delete_shader(vertex);
            gl.delete_shader(fragment);
            result
        }
    }

    fn u(&self, index: usize) -> Option<&glow::UniformLocation> {
        self.uniforms[index].as_ref()
    }
}

unsafe fn compile(gl: &glow::Context, kind: u32, source: &str) -> Result<glow::Shader, String> {
    // SAFETY: the caller owns the current GLES context on this thread.
    unsafe {
        let shader = gl.create_shader(kind)?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if gl.get_shader_compile_status(shader) {
            Ok(shader)
        } else {
            let error = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            Err(error)
        }
    }
}

struct Target {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    size: (i32, i32),
}

impl Target {
    unsafe fn new(gl: &glow::Context, size: (i32, i32)) -> Result<Self, String> {
        // SAFETY: the caller owns the current GLES context on this thread.
        unsafe {
            let tex = gl.create_texture()?;
            let fbo = match gl.create_framebuffer() {
                Ok(fbo) => fbo,
                Err(error) => {
                    gl.delete_texture(tex);
                    return Err(error);
                }
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, size.0, size.1);
            for param in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, glow::LINEAR as i32);
            }
            for param in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, glow::CLAMP_TO_EDGE as i32);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_texture(tex);
                gl.delete_framebuffer(fbo);
                return Err(format!(
                    "Cannot allocate GLES texture {}×{}",
                    size.0, size.1
                ));
            }
            Ok(Self { fbo, tex, size })
        }
    }

    unsafe fn delete(self, gl: &glow::Context) {
        // SAFETY: these live handles belong to the current GLES context.
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.tex);
        }
    }
}

pub struct Renderer {
    gl: glow::Context,
    vao: glow::VertexArray,
    scene_program: Program,
    blur_program: Program,
    glass_program: Program,
    wallpaper: Option<ImageTexture>,
    tab_masks: Option<ImageTexture>,
    tab_count: usize,
    host_glass: bool,
    context_lost: bool,
    tint: f32,
    blur_dp: f32,
    immersive_light: bool,
    targets: Option<(Target, Target, Target)>,
    last_scene: Option<(Layout, f32)>,
}

struct ImageTexture {
    id: glow::Texture,
    width: i32,
    height: i32,
}

impl ImageTexture {
    unsafe fn new(gl: &glow::Context, bytes: &[u8]) -> Result<Self, String> {
        let mut decoder =
            image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let (width, height) = decoder.dimensions();
        let mut pixels = vec![0; decoder.output_buffer_size().ok_or("Image too large")?];
        decoder.read_image(&mut pixels).map_err(|e| e.to_string())?;
        let (format, internal, channels) = if decoder.has_alpha() {
            (glow::RGBA, glow::RGBA8, 4)
        } else {
            (glow::RGB, glow::RGB8, 3)
        };
        let mut texture = None;
        // SAFETY: the caller holds the current GLES context.
        unsafe {
            Self::upload(
                gl,
                &mut texture,
                width as i32,
                height as i32,
                (format, internal, channels),
                &pixels,
            )?;
        }
        Ok(texture.expect("successful upload has a texture"))
    }

    unsafe fn upload(
        gl: &glow::Context,
        texture: &mut Option<Self>,
        width: i32,
        height: i32,
        (format, internal, channels): (u32, u32, usize),
        pixels: &[u8],
    ) -> Result<(), String> {
        let length = (width.max(0) as usize)
            .checked_mul(height.max(0) as usize)
            .and_then(|n| n.checked_mul(channels));
        if length != Some(pixels.len()) || width <= 0 || height <= 0 {
            return Err("Invalid image size or pixel data".into());
        }
        let reuse = texture
            .as_ref()
            .filter(|t| t.width == width && t.height == height);
        // SAFETY: the caller holds the current GLES context and pixels are tightly packed.
        unsafe {
            let id = if let Some(t) = reuse {
                t.id
            } else {
                gl.create_texture()?
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(id));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let data = glow::PixelUnpackData::Slice(Some(pixels));
            if reuse.is_some() {
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    width,
                    height,
                    format,
                    glow::UNSIGNED_BYTE,
                    data,
                );
            } else {
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    internal as i32,
                    width,
                    height,
                    0,
                    format,
                    glow::UNSIGNED_BYTE,
                    data,
                );
                for param in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, param, glow::LINEAR as i32);
                }
                for param in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, param, glow::CLAMP_TO_EDGE as i32);
                }
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            let error = gl.get_error();
            if error != glow::NO_ERROR {
                if reuse.is_none() {
                    gl.delete_texture(id);
                }
                return Err(format!("Texture upload failed: GLES error 0x{error:04x}"));
            }
            if reuse.is_none()
                && let Some(old) = texture.replace(Self { id, width, height })
            {
                gl.delete_texture(old.id);
            }
            Ok(())
        }
    }
}

impl Renderer {
    /// # Safety
    ///
    /// The supplied OpenGL ES 3 context must remain current on this thread for this
    /// renderer's lifetime, including destruction. The renderer owns its drawing state.
    pub unsafe fn new(gl: glow::Context) -> Result<Self, String> {
        // SAFETY: the current context is supplied by the caller.
        unsafe { Self::with_clear_material(gl, false) }
    }

    /// # Safety
    ///
    /// The same current-context requirements as [Self::new] apply.
    pub unsafe fn with_clear_material(gl: glow::Context, clear: bool) -> Result<Self, String> {
        // SAFETY: the current context is supplied by the caller.
        unsafe { Self::with_material(gl, clear, false, false) }
    }

    /// # Safety
    ///
    /// The same current-context requirements as [Self::new] apply.
    pub unsafe fn with_material(
        gl: glow::Context,
        clear: bool,
        soft_light: bool,
        skip_shading: bool,
    ) -> Result<Self, String> {
        // SAFETY: the caller provides and maintains a current GLES context.
        unsafe { Self::create(gl, clear, soft_light, skip_shading, false) }
    }

    /// Creates a transparent overlay. Supply a backdrop and tab masks before drawing.
    ///
    /// # Safety
    ///
    /// The same current-context requirements as [Self::new] apply.
    pub unsafe fn for_host(gl: glow::Context) -> Result<Self, String> {
        // SAFETY: the caller provides and maintains a current GLES context.
        unsafe { Self::create(gl, true, true, true, true) }
    }

    unsafe fn create(
        gl: glow::Context,
        clear: bool,
        soft_light: bool,
        skip_shading: bool,
        host_glass: bool,
    ) -> Result<Self, String> {
        // SAFETY: the caller provides and maintains a current GLES context.
        unsafe {
            let scene_source = include_str!("scene.frag");
            let host_source;
            let scene_source = if host_glass {
                host_source = scene_source.replacen('\n', "\n#define HOST_GLASS\n", 1);
                &host_source
            } else {
                scene_source
            };
            let scene_program = Program::new(
                &gl,
                scene_source,
                &[
                    "screen_size",
                    "density",
                    "scroll",
                    "wallpaper",
                    "photo_size",
                ],
            )?;
            let blur_program = match Program::new(
                &gl,
                include_str!("blur.frag"),
                &["source_tex", "target_size", "area_uv", "axis"],
            ) {
                Ok(program) => program,
                Err(error) => {
                    gl.delete_program(scene_program.id);
                    return Err(error);
                }
            };
            let mut defines = String::from("\n");
            for (enabled, name) in [
                (clear, "CLEAR_MATERIAL"),
                (soft_light, "SOFT_LIGHT"),
                (skip_shading, "SKIP_SHADING"),
                (host_glass, "HOST_GLASS"),
            ] {
                if enabled {
                    defines.push_str("#define ");
                    defines.push_str(name);
                    defines.push('\n');
                }
            }
            let source = include_str!("glass.frag").replacen('\n', &defines, 1);
            let glass_program = Program::new(
                &gl,
                &source,
                &[
                    "blur_tex",
                    "scene_tex",
                    "screen_size",
                    "roi",
                    "panel",
                    "slider",
                    "params",
                    "rtl",
                    "dark",
                    "ink_tex",
                    "transform",
                    "material",
                    "light_origin",
                ],
            );
            let result = glass_program.and_then(|glass_program| match gl.create_vertex_array() {
                Ok(vao) => Ok((glass_program, vao)),
                Err(error) => {
                    gl.delete_program(glass_program.id);
                    Err(error)
                }
            });
            let (glass_program, vao) = match result {
                Ok(pair) => pair,
                Err(error) => {
                    gl.delete_program(scene_program.id);
                    gl.delete_program(blur_program.id);
                    return Err(error);
                }
            };
            let images = if host_glass {
                Ok((None, None))
            } else {
                ImageTexture::new(&gl, include_bytes!("../assets/wallpaper_light.webp")).and_then(
                    |wallpaper| match ImageTexture::new(
                        &gl,
                        include_bytes!("../assets/tab-masks.webp"),
                    ) {
                        Ok(ink) => Ok((Some(wallpaper), Some(ink))),
                        Err(error) => {
                            gl.delete_texture(wallpaper.id);
                            Err(error)
                        }
                    },
                )
            };
            let (wallpaper, tab_masks) = match images {
                Ok(images) => images,
                Err(error) => {
                    gl.delete_vertex_array(vao);
                    gl.delete_program(scene_program.id);
                    gl.delete_program(blur_program.id);
                    gl.delete_program(glass_program.id);
                    return Err(error);
                }
            };
            Ok(Self {
                gl,
                vao,
                scene_program,
                blur_program,
                glass_program,
                wallpaper,
                tab_masks,
                tab_count: if host_glass { 0 } else { 4 },
                host_glass,
                context_lost: false,
                tint: -1.0,
                blur_dp: 8.0,
                immersive_light: false,
                targets: None,
                last_scene: None,
            })
        }
    }

    /// Upload an opaque, tightly packed RGBA8 backdrop in top-to-bottom row order.
    /// The host may provide a lower-resolution image of the same overlay viewport.
    pub fn set_backdrop_rgba(
        &mut self,
        width: i32,
        height: i32,
        pixels: &[u8],
    ) -> Result<(), String> {
        if !self.host_glass {
            return Err("Backdrop upload requires Renderer::for_host".into());
        }
        // SAFETY: the owner's GLES context is current.
        unsafe {
            ImageTexture::upload(
                &self.gl,
                &mut self.wallpaper,
                width,
                height,
                (glow::RGBA, glow::RGBA8, 4),
                pixels,
            )?;
        }
        self.last_scene = None;
        Ok(())
    }

    /// Upload a horizontal strip of equally sized R8 masks in logical tab order.
    /// Rows run top to bottom. Pair this count with Layout::count.
    pub fn set_tab_masks(
        &mut self,
        count: usize,
        width: i32,
        height: i32,
        pixels: &[u8],
    ) -> Result<(), String> {
        let count_i32 = i32::try_from(count).map_err(|_| "Invalid number of tabs")?;
        if !self.host_glass || count_i32 <= 0 || width % count_i32 != 0 || width / count_i32 < 2 {
            return Err("Invalid host tab atlas".into());
        }
        // SAFETY: the owner's GLES context is current.
        unsafe {
            ImageTexture::upload(
                &self.gl,
                &mut self.tab_masks,
                width,
                height,
                (glow::RED, glow::R8, 1),
                pixels,
            )?;
        }
        self.tab_count = count;
        Ok(())
    }

    /// Enable directional bevel lighting on the panel and selection.
    pub fn set_immersive_light(&mut self, enabled: bool) {
        self.immersive_light = enabled;
    }

    /// Tint is in [0, 1] and blur radius in [0, 24] dp. Zero blur uses the raw backdrop.
    pub fn set_material(&mut self, tint: f32, blur_dp: f32) -> Result<(), String> {
        if !(0.0..=1.0).contains(&tint) || !(0.0..=24.0).contains(&blur_dp) {
            return Err("Tint or blur out of range".into());
        }
        self.tint = tint;
        if self.blur_dp != blur_dp {
            self.blur_dp = blur_dp;
            self.last_scene = None;
        }
        Ok(())
    }

    #[cfg(target_os = "android")]
    pub(crate) fn context_lost(&mut self) {
        self.context_lost = true;
    }

    pub fn draw(&mut self, layout: Layout, frame: Frame, scroll: f32) -> Result<(), String> {
        self.draw_to_window(layout, frame, scroll, false)
    }

    /// Redraw only the glass band when the current back buffer has the same
    /// backdrop everywhere outside it. The window system must ensure this.
    pub fn redraw_glass_band(
        &mut self,
        layout: Layout,
        frame: Frame,
        scroll: f32,
    ) -> Result<(), String> {
        self.draw_to_window(layout, frame, scroll, true)
    }

    fn draw_to_window(
        &mut self,
        layout: Layout,
        frame: Frame,
        scroll: f32,
        reuse_back_buffer: bool,
    ) -> Result<(), String> {
        let (Some(wallpaper), Some(tab_masks)) = (&self.wallpaper, &self.tab_masks) else {
            return Err("Glass backdrop or tab atlas missing".into());
        };
        if layout.count != self.tab_count {
            return Err(format!(
                "Layout has {} tabs, atlas has {}",
                layout.count, self.tab_count
            ));
        }
        let width = layout.width as i32;
        let height = layout.height as i32;
        let roi = layout.lens_bounds();
        let blur_size = ((width + 1) / 2, (roi[3] as i32 + 1) / 2);
        // SAFETY: construction requires the context to stay current on the owning thread.
        unsafe {
            let gl = &self.gl;
            if self.targets.as_ref().is_none_or(|(scene, blur, _)| {
                scene.size != (width, height) || blur.size != blur_size
            }) {
                let scene = Target::new(gl, (width, height))?;
                let horizontal = match Target::new(gl, blur_size) {
                    Ok(target) => target,
                    Err(error) => {
                        scene.delete(gl);
                        return Err(error);
                    }
                };
                let vertical = match Target::new(gl, blur_size) {
                    Ok(target) => target,
                    Err(error) => {
                        scene.delete(gl);
                        horizontal.delete(gl);
                        return Err(error);
                    }
                };
                if let Some((a, b, c)) = self.targets.replace((scene, horizontal, vertical)) {
                    a.delete(gl);
                    b.delete(gl);
                    c.delete(gl);
                }
                self.last_scene = None;
            }
            let (scene, horizontal, vertical) = self
                .targets
                .as_ref()
                .expect("render targets allocated above");
            gl.bind_vertex_array(Some(self.vao));
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            let scene_changed = self.last_scene != Some((layout, scroll));
            if scene_changed {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.fbo));
                gl.viewport(0, 0, width, height);
                let program = &self.scene_program;
                gl.use_program(Some(program.id));
                gl.uniform_2_f32(program.u(0), layout.width, layout.height);
                gl.uniform_1_f32(program.u(1), layout.density);
                gl.uniform_1_f32(program.u(2), scroll);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(wallpaper.id));
                gl.uniform_1_i32(program.u(3), 0);
                gl.uniform_2_f32(
                    program.u(4),
                    wallpaper.width as f32,
                    wallpaper.height as f32,
                );
                gl.draw_arrays(glow::TRIANGLES, 0, 3);

                if self.blur_dp > 0.0 {
                    let program = &self.blur_program;
                    gl.use_program(Some(program.id));
                    gl.active_texture(glow::TEXTURE0);
                    gl.uniform_1_i32(program.u(0), 0);
                    gl.uniform_2_f32(program.u(1), blur_size.0 as f32, blur_size.1 as f32);
                    gl.viewport(0, 0, blur_size.0, blur_size.1);
                    let sigma = self.blur_dp * layout.density * 0.577_35 + 0.5;
                    let sigma_scale = sigma / 1.638;
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(horizontal.fbo));
                    gl.bind_texture(glow::TEXTURE_2D, Some(scene.tex));
                    gl.uniform_4_f32(
                        program.u(2),
                        0.0,
                        1.0 - (roi[1] + roi[3]) / layout.height,
                        1.0,
                        roi[3] / layout.height,
                    );
                    gl.uniform_2_f32(program.u(3), sigma_scale / layout.width, 0.0);
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(vertical.fbo));
                    gl.bind_texture(glow::TEXTURE_2D, Some(horizontal.tex));
                    gl.uniform_4_f32(program.u(2), 0.0, 0.0, 1.0, 1.0);
                    gl.uniform_2_f32(program.u(3), 0.0, sigma_scale / roi[3]);
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                }
                self.last_scene = Some((layout, scroll));
            }

            let [x, y, w, h] = glass_band(layout);
            let (left, bottom, right, top) = if reuse_back_buffer && !scene_changed {
                (x, y, x + w, y + h)
            } else {
                (0, 0, width, height)
            };
            if self.host_glass {
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
            } else {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(scene.fbo));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
                gl.blit_framebuffer(
                    left,
                    bottom,
                    right,
                    top,
                    left,
                    bottom,
                    right,
                    top,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, width, height);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x, y, w, h);
            let program = &self.glass_program;
            gl.use_program(Some(program.id));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(vertical.tex));
            gl.uniform_1_i32(program.u(0), 0);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(scene.tex));
            gl.uniform_1_i32(program.u(1), 1);
            gl.uniform_2_f32(program.u(2), layout.width, layout.height);
            gl.uniform_4_f32(program.u(3), roi[0], roi[1], roi[2], roi[3]);
            let dp = layout.density;
            let index = if layout.rtl {
                (layout.count - 1) as f32 - frame.index
            } else {
                frame.index
            };
            let center_x = layout.width / 2.0 + frame.panel_offset_dp * dp;
            let half_width = (layout.width - 72.0 * dp) / 2.0;
            let panel_scale = 1.0 + 8.0 * dp * frame.press / half_width;
            let slider_x = center_x + (index + 0.5 - layout.count as f32 / 2.0) * layout.tab_width;
            let slider_half_width = layout.tab_width * 0.5;
            gl.uniform_4_f32(
                program.u(4),
                center_x,
                layout.center_y,
                half_width,
                32.0 * dp,
            );
            gl.uniform_4_f32(
                program.u(5),
                slider_x,
                layout.center_y,
                slider_half_width,
                28.0 * dp,
            );
            gl.uniform_4_f32(
                program.u(6),
                dp,
                frame.press,
                layout.tab_width,
                layout.count as f32,
            );
            gl.uniform_1_i32(program.u(7), i32::from(layout.rtl));
            gl.uniform_1_i32(program.u(8), i32::from(layout.dark));
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(tab_masks.id));
            gl.uniform_1_i32(program.u(9), 2);
            gl.uniform_4_f32(
                program.u(10),
                frame.scale_x,
                frame.scale_y,
                panel_scale,
                frame.lighting,
            );
            gl.uniform_3_f32(
                program.u(11),
                self.tint,
                self.blur_dp,
                if self.immersive_light { 1.0 } else { 0.0 },
            );
            if self.immersive_light && frame.lighting > 0.0 {
                let [x, y] = frame.light_origin.unwrap_or([slider_x, layout.center_y]);
                gl.uniform_2_f32(program.u(12), x, y);
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.disable(glow::SCISSOR_TEST);
        }
        Ok(())
    }
}

pub(crate) fn glass_band(layout: Layout) -> [i32; 4] {
    let [_, top, _, height] = layout.lens_bounds();
    [
        0,
        (layout.height - top - height) as i32,
        layout.width as i32,
        height as i32,
    ]
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if self.context_lost {
            return;
        }
        // SAFETY: construction requires the context to stay current through destruction.
        unsafe {
            let gl = &self.gl;
            if let Some((a, b, c)) = self.targets.take() {
                a.delete(gl);
                b.delete(gl);
                c.delete(gl);
            }
            gl.delete_vertex_array(self.vao);
            gl.delete_program(self.scene_program.id);
            gl.delete_program(self.blur_program.id);
            gl.delete_program(self.glass_program.id);
            if let Some(texture) = self.wallpaper.take() {
                gl.delete_texture(texture.id);
            }
            if let Some(texture) = self.tab_masks.take() {
                gl.delete_texture(texture.id);
            }
        }
    }
}
