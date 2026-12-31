// SPDX-License-Identifier: AGPL-3.0-or-later
use std::ffi::{c_char, c_void, CString};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

use crate::core::logging::log;
use crate::functions::drawing::overlay_geom::{self, FLOATS_PER_VERTEX};

type GLenum = u32;
type GLint = i32;
type GLuint = u32;

const VIEWPORT: GLenum = 0x0BA2;
const CURRENT_PROGRAM: GLenum = 0x8B8D;
const ARRAY_BUFFER: GLenum = 0x8892;
const ARRAY_BUFFER_BINDING: GLenum = 0x8894;
const VERTEX_ARRAY_BINDING: GLenum = 0x85B5;
const FRAMEBUFFER: GLenum = 0x8D40;
const FRAMEBUFFER_BINDING: GLenum = 0x8CA6;
const BLEND: GLenum = 0x0BE2;
const SCISSOR_TEST: GLenum = 0x0C11;
const DEPTH_TEST: GLenum = 0x0B71;
const CULL_FACE: GLenum = 0x0B44;
const STENCIL_TEST: GLenum = 0x0B90;
const BLEND_SRC_RGB: GLenum = 0x80C9;
const BLEND_DST_RGB: GLenum = 0x80C8;
const BLEND_SRC_ALPHA: GLenum = 0x80CB;
const BLEND_DST_ALPHA: GLenum = 0x80CA;
const BLEND_EQUATION_RGB: GLenum = 0x8009;
const BLEND_EQUATION_ALPHA: GLenum = 0x883D;
const COLOR_WRITEMASK: GLenum = 0x0C23;
const SRC_ALPHA: GLenum = 0x0302;
const ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
const ONE: GLenum = 1;
const FUNC_ADD: GLenum = 0x8006;
const STREAM_DRAW: GLenum = 0x88E0;
const FLOAT: GLenum = 0x1406;
const TRIANGLES: GLenum = 4;
const VERTEX_SHADER: GLenum = 0x8B31;
const FRAGMENT_SHADER: GLenum = 0x8B30;
const COMPILE_STATUS: GLenum = 0x8B81;
const LINK_STATUS: GLenum = 0x8B82;

const VS: &str = "#version 100\nattribute vec2 a_pos;attribute vec4 a_col;uniform vec2 u_res;varying vec4 v_col;\
void main(){v_col=a_col;gl_Position=vec4(a_pos.x/u_res.x*2.0-1.0,1.0-a_pos.y/u_res.y*2.0,0.0,1.0);}";
const FS: &str = "#version 100\nprecision mediump float;varying vec4 v_col;void main(){gl_FragColor=v_col;}";

struct Gl {
    get_integerv: unsafe extern "C" fn(GLenum, *mut GLint),
    get_booleanv: unsafe extern "C" fn(GLenum, *mut u8),
    is_enabled: unsafe extern "C" fn(GLenum) -> u8,
    enable: unsafe extern "C" fn(GLenum),
    disable: unsafe extern "C" fn(GLenum),
    blend_func_separate: unsafe extern "C" fn(GLenum, GLenum, GLenum, GLenum),
    blend_equation_separate: unsafe extern "C" fn(GLenum, GLenum),
    color_mask: unsafe extern "C" fn(u8, u8, u8, u8),
    viewport: unsafe extern "C" fn(GLint, GLint, i32, i32),
    use_program: unsafe extern "C" fn(GLuint),
    bind_buffer: unsafe extern "C" fn(GLenum, GLuint),
    bind_vertex_array: unsafe extern "C" fn(GLuint),
    bind_framebuffer: unsafe extern "C" fn(GLenum, GLuint),
    buffer_data: unsafe extern "C" fn(GLenum, isize, *const c_void, GLenum),
    enable_vertex_attrib_array: unsafe extern "C" fn(GLuint),
    vertex_attrib_pointer: unsafe extern "C" fn(GLuint, GLint, GLenum, u8, i32, *const c_void),
    uniform2f: unsafe extern "C" fn(GLint, f32, f32),
    draw_arrays: unsafe extern "C" fn(GLenum, GLint, i32),
    read_pixels: Option<unsafe extern "C" fn(GLint, GLint, i32, i32, GLenum, GLenum, *mut c_void)>,
    probe: bool,
    frames: AtomicU64,
    program: GLuint,
    u_res: GLint,
    vbo: GLuint,
    vao: GLuint,
}

fn sym(name: &str) -> Option<usize> {
    let c = CString::new(name).ok()?;
    unsafe {
        let gp = crate::functions::drawing::gles_overlay::GET_PROC.load(Relaxed);
        if gp != 0 {
            let f: unsafe extern "C" fn(*const c_char) -> usize = std::mem::transmute(gp);
            let p = f(c.as_ptr());
            if p != 0 {
                return Some(p);
            }
        }
        let p = libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr());
        if !p.is_null() {
            return Some(p as usize);
        }
        let lib = libc::dlopen(c"libGLESv2.so.2".as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
        if lib.is_null() {
            return None;
        }
        let p = libc::dlsym(lib, c.as_ptr());
        (!p.is_null()).then_some(p as usize)
    }
}

macro_rules! load {
    ($name:literal) => {
        unsafe { std::mem::transmute::<usize, _>(sym($name).ok_or(concat!("missing ", $name))?) }
    };
}

impl Gl {
    fn init() -> Result<Gl, String> {
        type Gen = unsafe extern "C" fn(i32, *mut GLuint);
        type CreateShader = unsafe extern "C" fn(GLenum) -> GLuint;
        type ShaderSource =
            unsafe extern "C" fn(GLuint, i32, *const *const c_char, *const GLint);
        type GetIv = unsafe extern "C" fn(GLuint, GLenum, *mut GLint);
        type Attach = unsafe extern "C" fn(GLuint, GLuint);
        type Void1 = unsafe extern "C" fn(GLuint);
        type BindAttrib = unsafe extern "C" fn(GLuint, GLuint, *const c_char);
        type Loc = unsafe extern "C" fn(GLuint, *const c_char) -> GLint;
        let create_shader: CreateShader = load!("glCreateShader");
        let shader_source: ShaderSource = load!("glShaderSource");
        let compile_shader: Void1 = load!("glCompileShader");
        let get_shaderiv: GetIv = load!("glGetShaderiv");
        let delete_shader: Void1 = load!("glDeleteShader");
        let create_program: unsafe extern "C" fn() -> GLuint = load!("glCreateProgram");
        let attach_shader: Attach = load!("glAttachShader");
        let bind_attrib: BindAttrib = load!("glBindAttribLocation");
        let link_program: Void1 = load!("glLinkProgram");
        let get_programiv: GetIv = load!("glGetProgramiv");
        let get_uniform_location: Loc = load!("glGetUniformLocation");
        let gen_buffers: Gen = load!("glGenBuffers");
        let gen_vertex_arrays: Gen = load!("glGenVertexArrays");
        let get_shader_info_log: unsafe extern "C" fn(GLuint, i32, *mut i32, *mut c_char) =
            load!("glGetShaderInfoLog");
        let get_error: unsafe extern "C" fn() -> GLenum = load!("glGetError");
        let get_string: unsafe extern "C" fn(GLenum) -> *const c_char = load!("glGetString");

        let mut gl = Gl {
            get_integerv: load!("glGetIntegerv"),
            get_booleanv: load!("glGetBooleanv"),
            is_enabled: load!("glIsEnabled"),
            enable: load!("glEnable"),
            disable: load!("glDisable"),
            blend_func_separate: load!("glBlendFuncSeparate"),
            blend_equation_separate: load!("glBlendEquationSeparate"),
            color_mask: load!("glColorMask"),
            viewport: load!("glViewport"),
            use_program: load!("glUseProgram"),
            bind_buffer: load!("glBindBuffer"),
            bind_vertex_array: load!("glBindVertexArray"),
            bind_framebuffer: load!("glBindFramebuffer"),
            buffer_data: load!("glBufferData"),
            enable_vertex_attrib_array: load!("glEnableVertexAttribArray"),
            vertex_attrib_pointer: load!("glVertexAttribPointer"),
            uniform2f: load!("glUniform2f"),
            draw_arrays: load!("glDrawArrays"),
            read_pixels: sym("glReadPixels").map(|p| unsafe { std::mem::transmute(p) }),
            probe: crate::core::logging::dev_var("RAKIONE_DRAW_SELFTEST").is_some(),
            frames: AtomicU64::new(0),
            program: 0,
            u_res: -1,
            vbo: 0,
            vao: 0,
        };

        unsafe {
            let compile = |kind: GLenum, src: &str| -> Result<GLuint, String> {
                let s = create_shader(kind);
                let text = CString::new(src).map_err(|e| e.to_string())?;
                let p = text.as_ptr();
                shader_source(s, 1, &p, std::ptr::null());
                compile_shader(s);
                let mut ok = 0;
                get_shaderiv(s, COMPILE_STATUS, &mut ok);
                if ok == 0 {
                    let mut buf = [0 as c_char; 512];
                    let mut n = 0;
                    get_shader_info_log(s, 511, &mut n, buf.as_mut_ptr());
                    let info = std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
                    let ver = get_string(0x1F02);
                    let ver = if ver.is_null() {
                        "null".into()
                    } else {
                        std::ffi::CStr::from_ptr(ver).to_string_lossy().into_owned()
                    };
                    let err = get_error();
                    delete_shader(s);
                    return Err(format!(
                        "shader compile failed (kind {kind:#x}, id {s}, glError {err:#x}, GL_VERSION {ver:?}): {info}"
                    ));
                }
                Ok(s)
            };
            let vs = compile(VERTEX_SHADER, VS)?;
            let fs = compile(FRAGMENT_SHADER, FS)?;
            let prog = create_program();
            attach_shader(prog, vs);
            attach_shader(prog, fs);
            bind_attrib(prog, 0, c"a_pos".as_ptr());
            bind_attrib(prog, 1, c"a_col".as_ptr());
            link_program(prog);
            delete_shader(vs);
            delete_shader(fs);
            let mut ok = 0;
            get_programiv(prog, LINK_STATUS, &mut ok);
            if ok == 0 {
                return Err("program link failed".into());
            }
            gl.program = prog;
            gl.u_res = get_uniform_location(prog, c"u_res".as_ptr());

            let (mut old_vao, mut old_vbo) = (0, 0);
            (gl.get_integerv)(VERTEX_ARRAY_BINDING, &mut old_vao);
            (gl.get_integerv)(ARRAY_BUFFER_BINDING, &mut old_vbo);
            gen_buffers(1, &mut gl.vbo);
            gen_vertex_arrays(1, &mut gl.vao);
            (gl.bind_vertex_array)(gl.vao);
            (gl.bind_buffer)(ARRAY_BUFFER, gl.vbo);
            let stride = (FLOATS_PER_VERTEX * 4) as i32;
            (gl.enable_vertex_attrib_array)(0);
            (gl.vertex_attrib_pointer)(0, 2, FLOAT, 0, stride, std::ptr::null());
            (gl.enable_vertex_attrib_array)(1);
            (gl.vertex_attrib_pointer)(1, 4, FLOAT, 0, stride, (2 * 4) as *const c_void);
            (gl.bind_vertex_array)(old_vao as GLuint);
            (gl.bind_buffer)(ARRAY_BUFFER, old_vbo as GLuint);
        }
        Ok(gl)
    }

    unsafe fn probe_pixels(&self, height: i32) {
        let n = self.frames.fetch_add(1, Relaxed) + 1;
        let Some(read) = self.read_pixels else { return };
        if !self.probe || (n != 30 && n % 600 != 0) {
            return;
        }
        let px = |x: GLint, y_top: GLint| {
            let mut rgba = [0u8; 4];
            read(x, height - 1 - y_top, 1, 1, 0x1908, 0x1401, rgba.as_mut_ptr().cast());
            rgba
        };
        log!(&format!(
            "gles_overlay: selftest frame {n}: pixel(200,200)={:?} pixel(5,5)={:?}",
            px(200, 200),
            px(5, 5)
        ));
    }

    unsafe fn draw(&self, verts: &[f32]) {
        let geti = |p: GLenum| {
            let mut v = 0;
            (self.get_integerv)(p, &mut v);
            v
        };
        let on = |cap: GLenum| (self.is_enabled)(cap) != 0;
        let set = |cap: GLenum, v: bool| if v { (self.enable)(cap) } else { (self.disable)(cap) };

        let mut vp = [0; 4];
        (self.get_integerv)(VIEWPORT, vp.as_mut_ptr());
        let (prog, vbo, vao, fbo) = (
            geti(CURRENT_PROGRAM),
            geti(ARRAY_BUFFER_BINDING),
            geti(VERTEX_ARRAY_BINDING),
            geti(FRAMEBUFFER_BINDING),
        );
        let (blend, scissor, depth, cull, stencil) =
            (on(BLEND), on(SCISSOR_TEST), on(DEPTH_TEST), on(CULL_FACE), on(STENCIL_TEST));
        let bf = [
            geti(BLEND_SRC_RGB),
            geti(BLEND_DST_RGB),
            geti(BLEND_SRC_ALPHA),
            geti(BLEND_DST_ALPHA),
        ];
        let be = [geti(BLEND_EQUATION_RGB), geti(BLEND_EQUATION_ALPHA)];
        let mut cm = [1u8; 4];
        (self.get_booleanv)(COLOR_WRITEMASK, cm.as_mut_ptr());

        if vp[2] > 0 && vp[3] > 0 {
            (self.bind_framebuffer)(FRAMEBUFFER, 0);
            (self.viewport)(vp[0], vp[1], vp[2], vp[3]);
            set(SCISSOR_TEST, false);
            set(DEPTH_TEST, false);
            set(CULL_FACE, false);
            set(STENCIL_TEST, false);
            set(BLEND, true);
            (self.blend_func_separate)(SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ONE_MINUS_SRC_ALPHA);
            (self.blend_equation_separate)(FUNC_ADD, FUNC_ADD);
            (self.color_mask)(1, 1, 1, 1);
            (self.use_program)(self.program);
            (self.uniform2f)(self.u_res, vp[2] as f32, vp[3] as f32);
            (self.bind_vertex_array)(self.vao);
            (self.bind_buffer)(ARRAY_BUFFER, self.vbo);
            (self.buffer_data)(
                ARRAY_BUFFER,
                std::mem::size_of_val(verts) as isize,
                verts.as_ptr().cast(),
                STREAM_DRAW,
            );
            (self.draw_arrays)(TRIANGLES, 0, (verts.len() / FLOATS_PER_VERTEX) as i32);
            self.probe_pixels(vp[3]);
        }

        (self.bind_vertex_array)(vao as GLuint);
        (self.bind_buffer)(ARRAY_BUFFER, vbo as GLuint);
        (self.use_program)(prog as GLuint);
        (self.bind_framebuffer)(FRAMEBUFFER, fbo as GLuint);
        (self.viewport)(vp[0], vp[1], vp[2], vp[3]);
        set(BLEND, blend);
        set(SCISSOR_TEST, scissor);
        set(DEPTH_TEST, depth);
        set(CULL_FACE, cull);
        set(STENCIL_TEST, stencil);
        (self.blend_func_separate)(bf[0] as GLenum, bf[1] as GLenum, bf[2] as GLenum, bf[3] as GLenum);
        (self.blend_equation_separate)(be[0] as GLenum, be[1] as GLenum);
        (self.color_mask)(cm[0], cm[1], cm[2], cm[3]);
    }
}

enum State {
    Uninit,
    Ready(Gl),
    Disabled,
}

static STATE: Mutex<State> = Mutex::new(State::Uninit);

pub(crate) fn draw_frame() {
    let snapshot = crate::functions::drawing::drawing::with(|s| s.snapshot());
    if snapshot.is_empty() {
        return;
    }
    let Ok(mut st) = STATE.try_lock() else { return };
    if matches!(*st, State::Uninit) {
        *st = match Gl::init() {
            Ok(gl) => {
                log!("gles_overlay: GLES program ready, drawing overlay");
                State::Ready(gl)
            }
            Err(e) => {
                log!(&format!("gles_overlay: GL init failed ({e}): overlay disabled"));
                State::Disabled
            }
        };
    }
    let State::Ready(gl) = &*st else { return };
    let batch = overlay_geom::build(&snapshot);
    if batch.verts.is_empty() {
        return;
    }
    unsafe { gl.draw(&batch.verts) };
}
