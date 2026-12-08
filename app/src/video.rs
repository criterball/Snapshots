//! Video playback. Android: MediaPlayer (hardware decoding) draws into a SurfaceTexture bound to an
//! OpenGL "external" texture, which egui draws through a paint callback: no copies, so it starts
//! fast and stays smooth on slow phones. The desktop build shows the poster only.

use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Default, Debug)]
pub struct State {
    pub prepared: bool,
    pub playing: bool,
    pub ended: bool,
    pub failed: bool,
    pub pos_ms: u64,
    pub dur_ms: u64,
    pub w: u32,
    pub h: u32,
    /// A frame has been drawn into the texture.
    pub has_frame: bool,
}

#[derive(Clone, Copy, Debug)]
enum Cmd {
    Play,
    Pause,
    Seek(u64),
    Mute(bool),
}

struct Inner {
    path: String,
    muted: bool,
    looping: bool,
    #[cfg(target_os = "android")]
    gl: Option<android::Gl>,
    cmds: Vec<Cmd>,
    state: State,
    started: std::time::Instant,
    /// Time to the first frame (test driver).
    pub first_frame: Option<std::time::Duration>,
}

/// One video. Cheap to clone (shared).
#[derive(Clone)]
pub struct Video(Arc<Mutex<Inner>>);

impl Video {
    pub fn new(path: &str, muted: bool, looping: bool) -> Video {
        Video(Arc::new(Mutex::new(Inner {
            path: path.to_string(),
            muted,
            looping,
            #[cfg(target_os = "android")]
            gl: None,
            cmds: Vec::new(),
            state: State::default(),
            started: std::time::Instant::now(),
            first_frame: None,
        })))
    }

    pub fn path(&self) -> String {
        self.0.lock().unwrap().path.clone()
    }

    pub fn state(&self) -> State {
        self.0.lock().unwrap().state
    }

    pub fn first_frame(&self) -> Option<std::time::Duration> {
        self.0.lock().unwrap().first_frame
    }

    pub fn play(&self) {
        self.0.lock().unwrap().cmds.push(Cmd::Play);
    }
    pub fn pause(&self) {
        self.0.lock().unwrap().cmds.push(Cmd::Pause);
    }
    pub fn seek(&self, ms: u64) {
        self.0.lock().unwrap().cmds.push(Cmd::Seek(ms));
    }
    pub fn mute(&self, m: bool) {
        let mut g = self.0.lock().unwrap();
        g.muted = m;
        g.cmds.push(Cmd::Mute(m));
    }
    pub fn muted(&self) -> bool {
        self.0.lock().unwrap().muted
    }

    /// The egui shape that runs the player and draws its picture into `rect`.
    pub fn paint(&self, rect: egui::Rect) -> egui::PaintCallback {
        let me = self.clone();
        egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
                me.run(&info, painter);
            })),
        }
    }

    #[cfg(not(target_os = "android"))]
    fn run(&self, _: &egui::PaintCallbackInfo, _: &eframe::egui_glow::Painter) {
        let mut g = self.0.lock().unwrap();
        g.state.failed = true;
    }

    #[cfg(target_os = "android")]
    fn run(&self, _info: &egui::PaintCallbackInfo, painter: &eframe::egui_glow::Painter) {
        let mut g = self.0.lock().unwrap();
        if g.gl.is_none() {
            let (path, muted, looping) = (g.path.clone(), g.muted, g.looping);
            match android::Gl::new(painter.gl().clone(), &path, muted, looping) {
                Some(gl) => g.gl = Some(gl),
                None => {
                    g.state.failed = true;
                    return;
                }
            }
        }
        let cmds: Vec<Cmd> = std::mem::take(&mut g.cmds);
        let gl = g.gl.as_mut().unwrap();
        for c in cmds {
            gl.cmd(c);
        }
        let new_frame = gl.update();
        let mut st = gl.state();
        st.has_frame = g.state.has_frame || new_frame;
        if new_frame && g.first_frame.is_none() {
            g.first_frame = Some(g.started.elapsed());
        }
        g.state = st;
        if g.state.has_frame {
            g.gl.as_ref().unwrap().draw();
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{Cmd, State};
    use crate::plat::{video_class, with_env};
    use eframe::glow::{self, HasContext};
    use jni::objects::{GlobalRef, JFloatArray, JLongArray, JValue};
    use std::sync::Arc;

    const VS: &str = r#"#version 300 es
uniform mat4 tm;
out vec2 uv;
void main() {
    vec2 p = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0, (gl_VertexID & 2) == 0 ? -1.0 : 1.0);
    uv = (tm * vec4(p * 0.5 + 0.5, 0.0, 1.0)).xy;
    gl_Position = vec4(p, 0.0, 1.0);
}"#;
    const FS: &str = r#"#version 300 es
#extension GL_OES_EGL_image_external_essl3 : require
precision mediump float;
uniform samplerExternalOES tex;
in vec2 uv;
out vec4 color;
void main() { color = vec4(texture(tex, uv).rgb, 1.0); }"#;

    const TEXTURE_EXTERNAL_OES: u32 = 0x8D65;

    pub struct Gl {
        gl: Arc<glow::Context>,
        tex: glow::Texture,
        prog: glow::Program,
        vao: glow::VertexArray,
        obj: GlobalRef,
        m: [f32; 16],
    }

    impl Gl {
        pub fn new(gl: Arc<glow::Context>, path: &str, muted: bool, looping: bool) -> Option<Gl> {
            unsafe {
                let tex = gl.create_texture().ok()?;
                gl.bind_texture(TEXTURE_EXTERNAL_OES, Some(tex));
                gl.tex_parameter_i32(TEXTURE_EXTERNAL_OES, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(TEXTURE_EXTERNAL_OES, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(TEXTURE_EXTERNAL_OES, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(TEXTURE_EXTERNAL_OES, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                gl.bind_texture(TEXTURE_EXTERNAL_OES, None);
                let prog = gl.create_program().ok()?;
                for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                    let s = gl.create_shader(kind).ok()?;
                    gl.shader_source(s, src);
                    gl.compile_shader(s);
                    if !gl.get_shader_compile_status(s) {
                        crate::log(&format!("video shader: {}", gl.get_shader_info_log(s)));
                        return None;
                    }
                    gl.attach_shader(prog, s);
                    gl.delete_shader(s);
                }
                gl.link_program(prog);
                if !gl.get_program_link_status(prog) {
                    crate::log(&format!("video program: {}", gl.get_program_info_log(prog)));
                    return None;
                }
                let vao = gl.create_vertex_array().ok()?;
                let id = tex.0.get() as i32;
                let obj = with_env(|env| {
                    let p = env.new_string(path)?;
                    let o = env.new_object(
                        video_class().unwrap(),
                        "(ILjava/lang/String;ZZZ)V",
                        &[JValue::Int(id), JValue::Object(&p), JValue::Bool(muted as u8), JValue::Bool(looping as u8), JValue::Bool(1)],
                    )?;
                    env.new_global_ref(o)
                })?;
                let mut m = [0f32; 16];
                for i in 0..4 {
                    m[i * 5] = 1.0;
                }
                Some(Gl { gl, tex, prog, vao, obj, m })
            }
        }

        pub fn cmd(&mut self, c: Cmd) {
            let o = self.obj.as_obj();
            with_env(|env| {
                match c {
                    Cmd::Play => env.call_method(o, "play", "()V", &[])?,
                    Cmd::Pause => env.call_method(o, "pause", "()V", &[])?,
                    Cmd::Seek(ms) => env.call_method(o, "seek", "(J)V", &[JValue::Long(ms as i64)])?,
                    Cmd::Mute(m) => env.call_method(o, "mute", "(Z)V", &[JValue::Bool(m as u8)])?,
                };
                Ok(())
            });
        }

        /// Latches the newest frame; true if there was one.
        pub fn update(&mut self) -> bool {
            let o = self.obj.as_obj();
            let mut m = self.m;
            let got = with_env(|env| {
                let got = env.call_method(o, "update", "()Z", &[])?.z()?;
                if got {
                    let a = JFloatArray::from(env.call_method(o, "matrix", "()[F", &[])?.l()?);
                    env.get_float_array_region(&a, 0, &mut m)?;
                }
                Ok(got)
            })
            .unwrap_or(false);
            self.m = m;
            got
        }

        pub fn state(&self) -> State {
            let o = self.obj.as_obj();
            let mut v = [0i64; 5];
            with_env(|env| {
                let a = JLongArray::from(env.call_method(o, "state", "()[J", &[])?.l()?);
                env.get_long_array_region(&a, 0, &mut v)
            });
            State {
                prepared: v[0] & 1 != 0,
                playing: v[0] & 2 != 0,
                ended: v[0] & 4 != 0,
                failed: v[0] & 8 != 0,
                pos_ms: v[1].max(0) as u64,
                dur_ms: v[2].max(0) as u64,
                w: v[3].max(0) as u32,
                h: v[4].max(0) as u32,
                has_frame: false,
            }
        }

        pub fn draw(&self) {
            let gl = &self.gl;
            unsafe {
                gl.use_program(Some(self.prog));
                gl.bind_vertex_array(Some(self.vao));
                gl.disable(glow::BLEND);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(TEXTURE_EXTERNAL_OES, Some(self.tex));
                if let Some(l) = gl.get_uniform_location(self.prog, "tex") {
                    gl.uniform_1_i32(Some(&l), 0);
                }
                if let Some(l) = gl.get_uniform_location(self.prog, "tm") {
                    gl.uniform_matrix_4_f32_slice(Some(&l), false, &self.m);
                }
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                gl.bind_texture(TEXTURE_EXTERNAL_OES, None);
                gl.bind_vertex_array(None);
                gl.enable(glow::BLEND);
            }
        }
    }

    impl Drop for Gl {
        fn drop(&mut self) {
            let o = self.obj.as_obj();
            with_env(|env| env.call_method(o, "release", "()V", &[]).map(|_| ()));
            unsafe {
                self.gl.delete_texture(self.tex);
                self.gl.delete_program(self.prog);
                self.gl.delete_vertex_array(self.vao);
            }
        }
    }
}
