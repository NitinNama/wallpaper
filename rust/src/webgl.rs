//! WebGL for wallpapers with real 3D scenes, on top of ANGLE (`av_libglesv2.dll`, the same translation layer browsers use).
//!
//! Only loaded when a page asks for a WebGL context: a graphics driver costs more memory than everything else together.
//! Every page thread has its own Direct3D device, so pages never wait for each other.

use crate::canvas;
use crate::js::{self, Args, Elem, Val};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{HSTRING, Interface, PCSTR};

type P = *mut c_void;

macro_rules! library {
    ($($field:ident $sym:literal($($t:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Gl { $($field: unsafe extern "system" fn($($t),*) $(-> $r)?,)* }
        fn load(m: HMODULE) -> Result<Gl, String> {
            unsafe {
                // This ANGLE build exports its EGL functions with an underscore
                let find = |n: &str| {
                    let alt = n.replacen("egl", "EGL_", 1);
                    [n, &alt].iter().find_map(|n| GetProcAddress(m, PCSTR(CString::new(*n).unwrap().as_ptr() as _))).ok_or(format!("{n} is missing in ANGLE"))
                };
                Ok(Gl { $($field: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($t),*) $(-> $r)?>(find($sym)?),)* })
            }
        }
    };
}

library! {
    eCreateDevice "eglCreateDeviceANGLE"(i32, P, *const isize) -> P;
    eGetPlatformDisplay "eglGetPlatformDisplayEXT"(u32, P, *const i32) -> P;
    eInitialize "eglInitialize"(P, *mut i32, *mut i32) -> u32;
    eChooseConfig "eglChooseConfig"(P, *const i32, *mut P, i32, *mut i32) -> u32;
    eCreateContext "eglCreateContext"(P, P, P, *const i32) -> P;
    eCreatePbuffer "eglCreatePbufferSurface"(P, P, *const i32) -> P;
    eCreateWindow "eglCreateWindowSurface"(P, P, HWND, *const i32) -> P;
    eMakeCurrent "eglMakeCurrent"(P, P, P, P) -> u32;
    eSwapInterval "eglSwapInterval"(P, i32) -> u32;
    eSwapBuffers "eglSwapBuffers"(P, P) -> u32;
    eDestroySurface "eglDestroySurface"(P, P) -> u32;
    eDestroyContext "eglDestroyContext"(P, P) -> u32;
    eTerminate "eglTerminate"(P) -> u32;
    eGetError "eglGetError"() -> i32;
    ActiveTexture "glActiveTexture"(u32);
    AttachShader "glAttachShader"(u32, u32);
    BindAttribLocation "glBindAttribLocation"(u32, u32, *const c_char);
    BindBuffer "glBindBuffer"(u32, u32);
    BindBufferBase "glBindBufferBase"(u32, u32, u32);
    BindFramebuffer "glBindFramebuffer"(u32, u32);
    BindRenderbuffer "glBindRenderbuffer"(u32, u32);
    BindTexture "glBindTexture"(u32, u32);
    BindVertexArray "glBindVertexArray"(u32);
    BlendColor "glBlendColor"(f32, f32, f32, f32);
    BlendEquation "glBlendEquation"(u32);
    BlendEquationSeparate "glBlendEquationSeparate"(u32, u32);
    BlendFunc "glBlendFunc"(u32, u32);
    BlendFuncSeparate "glBlendFuncSeparate"(u32, u32, u32, u32);
    BlitFramebuffer "glBlitFramebuffer"(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
    BufferData "glBufferData"(u32, isize, *const u8, u32);
    BufferSubData "glBufferSubData"(u32, isize, isize, *const u8);
    CheckFramebufferStatus "glCheckFramebufferStatus"(u32) -> u32;
    Clear "glClear"(u32);
    ClearColor "glClearColor"(f32, f32, f32, f32);
    ClearDepthf "glClearDepthf"(f32);
    ClearStencil "glClearStencil"(i32);
    ColorMask "glColorMask"(u8, u8, u8, u8);
    CompileShader "glCompileShader"(u32);
    CopyTexImage2D "glCopyTexImage2D"(u32, i32, u32, i32, i32, i32, i32, i32);
    CopyTexSubImage2D "glCopyTexSubImage2D"(u32, i32, i32, i32, i32, i32, i32, i32);
    CreateProgram "glCreateProgram"() -> u32;
    CreateShader "glCreateShader"(u32) -> u32;
    CullFace "glCullFace"(u32);
    DeleteBuffers "glDeleteBuffers"(i32, *const u32);
    DeleteFramebuffers "glDeleteFramebuffers"(i32, *const u32);
    DeleteProgram "glDeleteProgram"(u32);
    DeleteRenderbuffers "glDeleteRenderbuffers"(i32, *const u32);
    DeleteShader "glDeleteShader"(u32);
    DeleteTextures "glDeleteTextures"(i32, *const u32);
    DeleteVertexArrays "glDeleteVertexArrays"(i32, *const u32);
    DepthFunc "glDepthFunc"(u32);
    DepthMask "glDepthMask"(u8);
    DepthRangef "glDepthRangef"(f32, f32);
    DetachShader "glDetachShader"(u32, u32);
    Disable "glDisable"(u32);
    DisableVertexAttribArray "glDisableVertexAttribArray"(u32);
    DrawArrays "glDrawArrays"(u32, i32, i32);
    DrawArraysInstanced "glDrawArraysInstanced"(u32, i32, i32, i32);
    DrawBuffers "glDrawBuffers"(i32, *const u32);
    DrawElements "glDrawElements"(u32, i32, u32, usize);
    DrawElementsInstanced "glDrawElementsInstanced"(u32, i32, u32, usize, i32);
    Enable "glEnable"(u32);
    EnableVertexAttribArray "glEnableVertexAttribArray"(u32);
    Finish "glFinish"();
    Flush "glFlush"();
    FramebufferRenderbuffer "glFramebufferRenderbuffer"(u32, u32, u32, u32);
    FramebufferTexture2D "glFramebufferTexture2D"(u32, u32, u32, u32, i32);
    FrontFace "glFrontFace"(u32);
    GenBuffers "glGenBuffers"(i32, *mut u32);
    GenFramebuffers "glGenFramebuffers"(i32, *mut u32);
    GenRenderbuffers "glGenRenderbuffers"(i32, *mut u32);
    GenTextures "glGenTextures"(i32, *mut u32);
    GenVertexArrays "glGenVertexArrays"(i32, *mut u32);
    GenerateMipmap "glGenerateMipmap"(u32);
    GetActiveUniform "glGetActiveUniform"(u32, u32, i32, *mut i32, *mut i32, *mut u32, *mut c_char);
    GetActiveAttrib "glGetActiveAttrib"(u32, u32, i32, *mut i32, *mut i32, *mut u32, *mut c_char);
    GetAttribLocation "glGetAttribLocation"(u32, *const c_char) -> i32;
    GetError "glGetError"() -> u32;
    GetFloatv "glGetFloatv"(u32, *mut f32);
    GetProgramInfoLog "glGetProgramInfoLog"(u32, i32, *mut i32, *mut c_char);
    GetProgramiv "glGetProgramiv"(u32, u32, *mut i32);
    GetShaderInfoLog "glGetShaderInfoLog"(u32, i32, *mut i32, *mut c_char);
    GetShaderiv "glGetShaderiv"(u32, u32, *mut i32);
    GetString "glGetString"(u32) -> *const c_char;
    GetUniformBlockIndex "glGetUniformBlockIndex"(u32, *const c_char) -> u32;
    GetUniformLocation "glGetUniformLocation"(u32, *const c_char) -> i32;
    IsEnabled "glIsEnabled"(u32) -> u8;
    LineWidth "glLineWidth"(f32);
    LinkProgram "glLinkProgram"(u32);
    MapBufferRange "glMapBufferRange"(u32, isize, isize, u32) -> *mut u8;
    PixelStorei "glPixelStorei"(u32, i32);
    PolygonOffset "glPolygonOffset"(f32, f32);
    ReadBuffer "glReadBuffer"(u32);
    ReadPixels "glReadPixels"(i32, i32, i32, i32, u32, u32, *mut u8);
    RenderbufferStorage "glRenderbufferStorage"(u32, u32, i32, i32);
    RenderbufferStorageMultisample "glRenderbufferStorageMultisample"(u32, i32, u32, i32, i32);
    Scissor "glScissor"(i32, i32, i32, i32);
    ShaderSource "glShaderSource"(u32, i32, *const *const c_char, *const i32);
    StencilFunc "glStencilFunc"(u32, i32, u32);
    StencilMask "glStencilMask"(u32);
    StencilOp "glStencilOp"(u32, u32, u32);
    TexImage2D "glTexImage2D"(u32, i32, i32, i32, i32, i32, u32, u32, *const u8);
    TexImage3D "glTexImage3D"(u32, i32, i32, i32, i32, i32, i32, u32, u32, *const u8);
    TexParameterf "glTexParameterf"(u32, u32, f32);
    TexParameteri "glTexParameteri"(u32, u32, i32);
    TexStorage2D "glTexStorage2D"(u32, i32, u32, i32, i32);
    TexStorage3D "glTexStorage3D"(u32, i32, u32, i32, i32, i32);
    TexSubImage2D "glTexSubImage2D"(u32, i32, i32, i32, i32, i32, u32, u32, *const u8);
    TexSubImage3D "glTexSubImage3D"(u32, i32, i32, i32, i32, i32, i32, i32, u32, u32, *const u8);
    Uniform1f "glUniform1f"(i32, f32);
    Uniform2f "glUniform2f"(i32, f32, f32);
    Uniform3f "glUniform3f"(i32, f32, f32, f32);
    Uniform4f "glUniform4f"(i32, f32, f32, f32, f32);
    Uniform1i "glUniform1i"(i32, i32);
    Uniform2i "glUniform2i"(i32, i32, i32);
    Uniform3i "glUniform3i"(i32, i32, i32, i32);
    Uniform4i "glUniform4i"(i32, i32, i32, i32, i32);
    Uniform1ui "glUniform1ui"(i32, u32);
    Uniform1fv "glUniform1fv"(i32, i32, *const f32);
    Uniform2fv "glUniform2fv"(i32, i32, *const f32);
    Uniform3fv "glUniform3fv"(i32, i32, *const f32);
    Uniform4fv "glUniform4fv"(i32, i32, *const f32);
    Uniform1iv "glUniform1iv"(i32, i32, *const i32);
    Uniform2iv "glUniform2iv"(i32, i32, *const i32);
    Uniform3iv "glUniform3iv"(i32, i32, *const i32);
    Uniform4iv "glUniform4iv"(i32, i32, *const i32);
    UniformBlockBinding "glUniformBlockBinding"(u32, u32, u32);
    UniformMatrix2fv "glUniformMatrix2fv"(i32, i32, u8, *const f32);
    UniformMatrix3fv "glUniformMatrix3fv"(i32, i32, u8, *const f32);
    UniformMatrix4fv "glUniformMatrix4fv"(i32, i32, u8, *const f32);
    UnmapBuffer "glUnmapBuffer"(u32) -> u8;
    UseProgram "glUseProgram"(u32);
    ValidateProgram "glValidateProgram"(u32);
    VertexAttrib1f "glVertexAttrib1f"(u32, f32);
    VertexAttrib2f "glVertexAttrib2f"(u32, f32, f32);
    VertexAttrib3f "glVertexAttrib3f"(u32, f32, f32, f32);
    VertexAttrib4f "glVertexAttrib4f"(u32, f32, f32, f32, f32);
    VertexAttribDivisor "glVertexAttribDivisor"(u32, u32);
    VertexAttribIPointer "glVertexAttribIPointer"(u32, i32, u32, i32, usize);
    VertexAttribPointer "glVertexAttribPointer"(u32, i32, u32, u8, i32, usize);
    Viewport "glViewport"(i32, i32, i32, i32);
}

static LIB: OnceLock<Result<Gl, String>> = OnceLock::new();

fn lib() -> Result<&'static Gl, String> {
    LIB.get_or_init(|| unsafe {
        let path = crate::exe_dir().join("av_libglesv2.dll");
        let m = LoadLibraryExW(&HSTRING::from(path.as_os_str()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| format!("{}: {e}", path.display()))?;
        load(m)
    })
    .as_ref()
    .map_err(|e| e.clone())
}
fn g() -> &'static Gl {
    LIB.get().and_then(|l| l.as_ref().ok()).expect("a context exists")
}

/// Where a visible WebGL canvas goes.
#[derive(Clone, Copy)]
pub enum Target {
    Window(HWND),
    /// Nothing on screen; `read_back` returns the picture (tests and screenshots).
    Hidden,
}

struct Context {
    cx: P,
    surface: P,
    /// Size of the visible canvas, None while it is not part of the page.
    want: Option<(i32, i32)>,
    /// Size of the surface that exists. It is made with the first drawing, because pages set width and height one after the other.
    shown: Option<(i32, i32)>,
    drawn: bool,
    flip: bool,
    premultiply: bool,
}

struct Page {
    display: P,
    config: P,
    target: Target,
    list: Vec<Context>,
    overlay: Option<Overlay>,
    _device: ID3D11Device,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
    static STRONG: Cell<bool> = const { Cell::new(false) };
    static TARGET: Cell<Target> = const { Cell::new(Target::Hidden) };
    static CURRENT: Cell<i32> = const { Cell::new(-1) };
    static LOST: Cell<bool> = const { Cell::new(false) };
    /// Asked for a copy of the next picture
    static CAPTURE: Cell<bool> = const { Cell::new(false) };
    static CAPTURED: RefCell<Option<(u32, u32, Vec<u8>)>> = const { RefCell::new(None) };
}

pub fn capture_next() {
    CAPTURE.set(true);
}
pub fn captured() -> Option<(u32, u32, Vec<u8>)> {
    CAPTURED.take()
}
/// True once after the driver was reset
pub fn lost() -> bool {
    LOST.take()
}

/// Uses the graphics chip with the most memory instead of the most frugal one.
pub fn prefer_strong(yes: bool) {
    STRONG.set(yes);
}
pub fn set_target(t: Target) {
    TARGET.set(t);
}

/// The graphics chip for the page. Scenes that are only read back run on the frugal chip,
/// pictures for a window on the one that drives the monitor, so nothing has to be copied between chips.
fn adapter(target: Target, visible: bool) -> Option<IDXGIAdapter1> {
    let strong = STRONG.get();
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let all: Vec<IDXGIAdapter1> = (0..8).map_while(|i| f.EnumAdapters1(i).ok()).filter(|a| a.GetDesc1().is_ok_and(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)).collect();
        if let (Target::Window(h), true) = (target, visible) {
            use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
            let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let hit = all.iter().find(|a| (0..8).map_while(|i| a.EnumOutputs(i).ok()).any(|o| o.GetDesc().is_ok_and(|d| d.Monitor == m)));
            if let Some(a) = hit {
                return Some(a.clone());
            }
        }
        let memory = |a: &IDXGIAdapter1| a.GetDesc1().map_or(0, |d| d.DedicatedVideoMemory);
        if strong { all.into_iter().max_by_key(memory) } else { all.into_iter().min_by_key(memory) }
    }
}

fn open_page(visible: bool, depth: bool) -> Result<Page, String> {
    let l = lib()?;
    let target = TARGET.get();
    unsafe {
        let a = adapter(target, visible).ok_or("no graphics adapter")?;
        let mut dev = None;
        // One thread per device, no helper threads of the driver: this halves the memory on Intel chips
        D3D11CreateDevice(&a, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]), D3D11_SDK_VERSION, Some(&mut dev), None, None)
            .map_err(|e| format!("Direct3D: {e}"))?;
        let dev = dev.ok_or("Direct3D: no device")?;
        let d = (l.eCreateDevice)(0x33A1, dev.as_raw(), std::ptr::null()); // EGL_D3D11_DEVICE_ANGLE
        let display = (l.eGetPlatformDisplay)(0x313F, d, [0x3038].as_ptr()); // EGL_PLATFORM_DEVICE_EXT
        if display.is_null() || (l.eInitialize)(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
            return Err(format!("ANGLE does not start ({:x})", (l.eGetError)()));
        }
        // R, G, B, A 8 bits; ES3; window and pbuffer
        let want = [0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3025, if depth { 24 } else { 0 }, 0x3026, 0, 0x3040, 0x40, 0x3033, 5, 0x3038];
        let (mut config, mut n) = (std::ptr::null_mut(), 0);
        if (l.eChooseConfig)(display, want.as_ptr(), &mut config, 1, &mut n) == 0 || n < 1 {
            return Err("ANGLE has no suitable config".into());
        }
        Ok(Page { display, config, target, list: Vec::new(), overlay: None, _device: dev })
    }
}

/// Creates a context and returns its number.
fn create(a: &Args) -> Result<Val, String> {
    let visible = a.b(0);
    let made = PAGE.with_borrow_mut(|p| -> Result<usize, String> {
        if p.is_none() {
            *p = Some(open_page(visible, a.b(1))?);
        }
        let (p, l) = (p.as_mut().unwrap(), lib()?);
        unsafe {
            let cx = (l.eCreateContext)(p.display, p.config, std::ptr::null_mut(), [0x3098, 3, 0x3038].as_ptr());
            let surface = (l.eCreatePbuffer)(p.display, p.config, [0x3057, 4, 0x3056, 4, 0x3038].as_ptr());
            if cx.is_null() || surface.is_null() || (l.eMakeCurrent)(p.display, surface, surface, cx) == 0 {
                return Err(format!("no WebGL context ({:x})", (l.eGetError)()));
            }
            p.list.push(Context { cx, surface, want: None, shown: None, drawn: false, flip: false, premultiply: false });
            CURRENT.set(p.list.len() as i32 - 1);
            Ok(p.list.len() - 1)
        }
    });
    match made {
        Ok(i) => Ok(js::number(i as f64)),
        Err(e) => {
            crate::log(&format!("WebGL: {e}"));
            Ok(js::number(-1.0))
        }
    }
}

/// glShow(context, width, height): the canvas is part of the page, or no longer with a size of 0
fn show(a: &Args) -> Result<Val, String> {
    let (i, w, h) = (a.i(0) as usize, a.i(1), a.i(2));
    PAGE.with_borrow_mut(|p| {
        if let Some(c) = p.as_mut().and_then(|p| p.list.get_mut(i)) {
            c.want = (w > 0 && h > 0).then_some((w, h));
        }
    });
    Ok(js::undefined())
}

/// Before drawing: connects the context with the window once its canvas is part of the page or changed its size.
fn prepare(a: &Args) -> Result<(), String> {
    PAGE.with_borrow_mut(|p| {
        let Some(p) = p else { return Ok(()) };
        let (d, conf, target) = (p.display, p.config, p.target);
        let Some(c) = p.list.get_mut(a.data as usize) else { return Ok(()) };
        c.drawn = true;
        let Some((w, h)) = c.want.filter(|w| c.shown != Some(*w)) else { return Ok(()) };
        let l = g();
        unsafe {
            (l.eMakeCurrent)(d, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            (l.eDestroySurface)(d, c.surface);
            c.surface = match target {
                // EGL_FIXED_SIZE_ANGLE: the picture may be smaller than the window and gets stretched, as with CSS
                Target::Window(hwnd) => (l.eCreateWindow)(d, conf, hwnd, [0x3201, 1, 0x3057, w, 0x3056, h, 0x3038].as_ptr()),
                Target::Hidden => (l.eCreatePbuffer)(d, conf, [0x3057, w, 0x3056, h, 0x3038].as_ptr()),
            };
            let e = (l.eGetError)();
            if (l.eMakeCurrent)(d, c.surface, c.surface, c.cx) == 0 {
                return Err(format!("the window does not take a WebGL picture ({e:x})"));
            }
            (l.eSwapInterval)(d, 0);
        }
        CURRENT.set(a.data);
        c.shown = Some((w, h));
        Ok(())
    })
}

/// The character grid in front of a WebGL picture, blended with `screen`. It has a context of its own, so the page keeps its state.
struct Overlay {
    cx: P,
    size: (i32, i32),
    program: u32,
}

struct Strips<'a>(&'a Gl);
impl crate::grid::Sink for Strips<'_> {
    fn strip(&mut self, x: i32, y: i32, w: i32, h: i32, stride: i32, px: &[u32]) {
        unsafe {
            (self.0.PixelStorei)(0x0CF2, stride); // UNPACK_ROW_LENGTH
            (self.0.TexSubImage2D)(0x0DE1, 0, x, y, w, h, 0x1908, 0x1401, px.as_ptr() as _);
        }
    }
}

/// Lets the grid draw into the texture of the overlay.
pub fn overlay(w: i32, h: i32, draw: impl FnOnce(&mut dyn crate::grid::Sink)) {
    PAGE.with_borrow_mut(|p| {
        let Some(p) = p else { return };
        let Some(c) = p.list.iter().find(|c| c.shown.is_some()) else { return };
        let l = g();
        unsafe {
            if p.overlay.is_none() {
                let cx = (l.eCreateContext)(p.display, p.config, std::ptr::null_mut(), [0x3098, 3, 0x3038].as_ptr());
                (l.eMakeCurrent)(p.display, c.surface, c.surface, cx);
                let shader = |kind: u32, src: &CStr| {
                    let s = (l.CreateShader)(kind);
                    (l.ShaderSource)(s, 1, &src.as_ptr(), std::ptr::null());
                    (l.CompileShader)(s);
                    s
                };
                let program = (l.CreateProgram)();
                (l.AttachShader)(program, shader(0x8B31, c"#version 300 es\nout vec2 q; void main(){ vec2 v = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0); q = vec2(v.x, -v.y) * 0.5 + 0.5; gl_Position = vec4(v, 0.0, 1.0); }"));
                (l.AttachShader)(program, shader(0x8B30, c"#version 300 es\nprecision highp float; in vec2 q; out vec4 o; uniform sampler2D t; void main(){ o = vec4(texture(t, q).bgr, 1.0); }"));
                (l.LinkProgram)(program);
                p.overlay = Some(Overlay { cx, size: (0, 0), program });
            }
            let o = p.overlay.as_mut().unwrap();
            (l.eMakeCurrent)(p.display, c.surface, c.surface, o.cx);
            CURRENT.set(-1);
            if o.size != (w, h) {
                o.size = (w, h);
                let mut t = 0;
                (l.GenTextures)(1, &mut t);
                (l.BindTexture)(0x0DE1, t);
                (l.TexStorage2D)(0x0DE1, 1, 0x8058, w, h);
                (l.TexParameteri)(0x0DE1, 0x2801, 0x2601);
                (l.TexParameteri)(0x0DE1, 0x2800, 0x2601);
            }
        }
        draw(&mut Strips(l));
    })
}

/// Makes the context of a call current. Pages rarely have more than one.
#[inline]
fn enter(a: &Args) {
    if CURRENT.get() != a.data {
        PAGE.with_borrow(|p| {
            if let Some((p, c)) = p.as_ref().and_then(|p| Some((p, p.list.get(a.data as usize)?))) {
                unsafe { (g().eMakeCurrent)(p.display, c.surface, c.surface, c.cx) };
                CURRENT.set(a.data);
            }
        });
    }
}

/// Shows the finished frame. Returns true when a visible canvas was drawn.
pub fn present() -> bool {
    if CAPTURE.get() && PAGE.with_borrow(|p| p.as_ref().is_some_and(|p| p.list.iter().any(|c| c.shown.is_some() && c.drawn))) {
        CAPTURE.set(false);
        CAPTURED.set(read_back());
    }
    PAGE.with_borrow_mut(|p| {
        let Some(p) = p else { return false };
        let mut any = false;
        for (i, c) in p.list.iter_mut().enumerate() {
            if c.shown.is_none() || !std::mem::take(&mut c.drawn) {
                continue;
            }
            any = true;
            if let (Some(o), Some((w, h))) = (&p.overlay, c.shown) {
                let l = g();
                unsafe {
                    (l.eMakeCurrent)(p.display, c.surface, c.surface, o.cx);
                    CURRENT.set(-1);
                    (l.Viewport)(0, 0, w, h);
                    (l.UseProgram)(o.program);
                    (l.Enable)(0x0BE2);
                    (l.BlendFunc)(1, 0x0301); // screen: one, one minus source
                    (l.DrawArrays)(4, 0, 3);
                }
            }
            if let Target::Window(_) = p.target {
                unsafe {
                    if CURRENT.get() != i as i32 {
                        (g().eMakeCurrent)(p.display, c.surface, c.surface, c.cx);
                        CURRENT.set(i as i32);
                    }
                    if (g().eSwapBuffers)(p.display, c.surface) == 0 && (g().eGetError)() == 0x300E {
                        LOST.set(true); // EGL_CONTEXT_LOST
                    }
                }
            } else {
                // Nothing is shown that would send off the work
                unsafe { (g().Finish)() };
            }
        }
        any
    })
}

/// Size of the canvas a WebGL context shows.
pub fn shown() -> Option<(i32, i32)> {
    PAGE.with_borrow(|p| p.as_ref()?.list.iter().find_map(|c| c.shown))
}

/// The visible picture as RGBA, top line first.
pub fn read_back() -> Option<(u32, u32, Vec<u8>)> {
    PAGE.with_borrow(|p| {
        let p = p.as_ref()?;
        let (i, c) = p.list.iter().enumerate().find(|(_, c)| c.shown.is_some())?;
        let (w, h) = c.shown?;
        let l = g();
        let mut b = vec![0u8; (w * h * 4) as usize];
        unsafe {
            (l.eMakeCurrent)(p.display, c.surface, c.surface, c.cx);
            CURRENT.set(i as i32);
            (l.BindFramebuffer)(0x8D40, 0);
            (l.BindBuffer)(0x88EB, 0);
            (l.PixelStorei)(0x0D05, 1);
            (l.ReadPixels)(0, 0, w, h, 0x1908, 0x1401, b.as_mut_ptr());
        }
        let row = w as usize * 4;
        let flipped = b.chunks_exact(row).rev().flat_map(|r| r.iter().copied()).collect();
        Some((w as u32, h as u32, flipped))
    })
}

pub fn close() {
    CURRENT.set(-1);
    if let Some(p) = PAGE.take() {
        let l = g();
        unsafe {
            (l.eMakeCurrent)(p.display, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if let Some(o) = &p.overlay {
                (l.eDestroyContext)(p.display, o.cx);
            }
            for c in &p.list {
                (l.eDestroySurface)(p.display, c.surface);
                (l.eDestroyContext)(p.display, c.cx);
            }
            (l.eTerminate)(p.display);
        }
    }
}

fn with_context<R>(a: &Args, f: impl FnOnce(&mut Context) -> R) -> Option<R> {
    PAGE.with_borrow_mut(|p| p.as_mut()?.list.get_mut(a.data as usize).map(f))
}

/// Converts a call argument to a C type.
trait Arg {
    fn arg(a: &Args, i: usize) -> Self;
}
impl Arg for u32 {
    fn arg(a: &Args, i: usize) -> u32 {
        a.u(i)
    }
}
impl Arg for i32 {
    fn arg(a: &Args, i: usize) -> i32 {
        a.i(i)
    }
}
impl Arg for f32 {
    fn arg(a: &Args, i: usize) -> f32 {
        a.f32(i)
    }
}
impl Arg for usize {
    fn arg(a: &Args, i: usize) -> usize {
        a.f(i).max(0.0) as usize
    }
}
/// Booleans
impl Arg for u8 {
    fn arg(a: &Args, i: usize) -> u8 {
        a.b(i) as u8
    }
}
/// JavaScript sees locations one higher, so that 0 is not mistaken for "missing".
fn loc(a: &Args) -> i32 {
    a.i(0) - 1
}
fn cstr(s: String) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
fn info(get: impl FnOnce(i32, *mut i32, *mut c_char)) -> String {
    let (mut b, mut n) = (vec![0u8; 8192], 0);
    get(b.len() as i32, &mut n, b.as_mut_ptr() as _);
    String::from_utf8_lossy(&b[..n.max(0) as usize]).into_owned()
}

type Entry = (&'static str, js::Native);

/// Functions whose arguments only need converting.
macro_rules! plain {
    ($($js:literal $f:ident($($t:ty),*);)*) => {
        &[$(($js, |a| {
            enter(a);
            #[allow(unused_mut, unused_variables)]
            let mut i = 0;
            #[allow(unused_unsafe)]
            unsafe { (g().$f)($({ i += 1; <$t>::arg(a, i - 1) }),*) };
            Ok(js::undefined())
        })),*]
    };
}
macro_rules! uniforms {
    ($($js:literal $f:ident($($t:ty),*);)*) => {
        &[$(($js, |a| {
            enter(a);
            let mut i = 1;
            unsafe { (g().$f)(loc(a), $({ i += 1; <$t>::arg(a, i - 1) }),*) };
            Ok(js::undefined())
        })),*]
    };
}
macro_rules! draws {
    ($($js:literal $f:ident($($t:ty),*);)*) => {
        &[$(($js, |a| {
            enter(a);
            prepare(a)?;
            let mut i = 0;
            unsafe { (g().$f)($({ i += 1; <$t>::arg(a, i - 1) }),*) };
            Ok(js::undefined())
        })),*]
    };
}
macro_rules! objects {
    ($($new:literal $gen:ident, $del:literal $rm:ident;)*) => {
        &[$(($new, |a| {
            enter(a);
            let mut n = 0u32;
            unsafe { (g().$gen)(1, &mut n) };
            Ok(js::number(n as f64))
        }), ($del, |a| {
            enter(a);
            unsafe { (g().$rm)(1, &a.u(0)) };
            Ok(js::undefined())
        })),*]
    };
}

const PLAIN: &[Entry] = plain! {
    "activeTexture" ActiveTexture(u32);
    "attachShader" AttachShader(u32, u32);
    "bindBuffer" BindBuffer(u32, u32);
    "bindBufferBase" BindBufferBase(u32, u32, u32);
    "bindFramebuffer" BindFramebuffer(u32, u32);
    "bindRenderbuffer" BindRenderbuffer(u32, u32);
    "bindTexture" BindTexture(u32, u32);
    "bindVertexArray" BindVertexArray(u32);
    "blendColor" BlendColor(f32, f32, f32, f32);
    "blendEquation" BlendEquation(u32);
    "blendEquationSeparate" BlendEquationSeparate(u32, u32);
    "blendFunc" BlendFunc(u32, u32);
    "blendFuncSeparate" BlendFuncSeparate(u32, u32, u32, u32);
    "clearColor" ClearColor(f32, f32, f32, f32);
    "clearDepth" ClearDepthf(f32);
    "clearStencil" ClearStencil(i32);
    "colorMask" ColorMask(u8, u8, u8, u8);
    "compileShader" CompileShader(u32);
    "copyTexImage2D" CopyTexImage2D(u32, i32, u32, i32, i32, i32, i32, i32);
    "copyTexSubImage2D" CopyTexSubImage2D(u32, i32, i32, i32, i32, i32, i32, i32);
    "cullFace" CullFace(u32);
    "deleteProgram" DeleteProgram(u32);
    "deleteShader" DeleteShader(u32);
    "depthFunc" DepthFunc(u32);
    "depthMask" DepthMask(u8);
    "depthRange" DepthRangef(f32, f32);
    "detachShader" DetachShader(u32, u32);
    "disable" Disable(u32);
    "disableVertexAttribArray" DisableVertexAttribArray(u32);
    "enable" Enable(u32);
    "enableVertexAttribArray" EnableVertexAttribArray(u32);
    "finish" Finish();
    "flush" Flush();
    "framebufferRenderbuffer" FramebufferRenderbuffer(u32, u32, u32, u32);
    "framebufferTexture2D" FramebufferTexture2D(u32, u32, u32, u32, i32);
    "frontFace" FrontFace(u32);
    "generateMipmap" GenerateMipmap(u32);
    "lineWidth" LineWidth(f32);
    "linkProgram" LinkProgram(u32);
    "polygonOffset" PolygonOffset(f32, f32);
    "readBuffer" ReadBuffer(u32);
    "renderbufferStorage" RenderbufferStorage(u32, u32, i32, i32);
    "renderbufferStorageMultisample" RenderbufferStorageMultisample(u32, i32, u32, i32, i32);
    "scissor" Scissor(i32, i32, i32, i32);
    "stencilFunc" StencilFunc(u32, i32, u32);
    "stencilMask" StencilMask(u32);
    "stencilOp" StencilOp(u32, u32, u32);
    "texParameterf" TexParameterf(u32, u32, f32);
    "texParameteri" TexParameteri(u32, u32, i32);
    "texStorage2D" TexStorage2D(u32, i32, u32, i32, i32);
    "texStorage3D" TexStorage3D(u32, i32, u32, i32, i32, i32);
    "uniformBlockBinding" UniformBlockBinding(u32, u32, u32);
    "useProgram" UseProgram(u32);
    "validateProgram" ValidateProgram(u32);
    "vertexAttrib1f" VertexAttrib1f(u32, f32);
    "vertexAttrib2f" VertexAttrib2f(u32, f32, f32);
    "vertexAttrib3f" VertexAttrib3f(u32, f32, f32, f32);
    "vertexAttrib4f" VertexAttrib4f(u32, f32, f32, f32, f32);
    "vertexAttribDivisor" VertexAttribDivisor(u32, u32);
    "vertexAttribIPointer" VertexAttribIPointer(u32, i32, u32, i32, usize);
    "vertexAttribPointer" VertexAttribPointer(u32, i32, u32, u8, i32, usize);
    "viewport" Viewport(i32, i32, i32, i32);
};
const UNIFORMS: &[Entry] = uniforms! {
    "uniform1f" Uniform1f(f32);
    "uniform2f" Uniform2f(f32, f32);
    "uniform3f" Uniform3f(f32, f32, f32);
    "uniform4f" Uniform4f(f32, f32, f32, f32);
    "uniform1i" Uniform1i(i32);
    "uniform2i" Uniform2i(i32, i32);
    "uniform3i" Uniform3i(i32, i32, i32);
    "uniform4i" Uniform4i(i32, i32, i32, i32);
    "uniform1ui" Uniform1ui(u32);
};
const DRAWS: &[Entry] = draws! {
    "blitFramebuffer" BlitFramebuffer(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
    "clear" Clear(u32);
    "drawArrays" DrawArrays(u32, i32, i32);
    "drawArraysInstanced" DrawArraysInstanced(u32, i32, i32, i32);
    "drawElements" DrawElements(u32, i32, u32, usize);
    "drawElementsInstanced" DrawElementsInstanced(u32, i32, u32, usize, i32);
};
const OBJECTS: &[Entry] = objects! {
    "createBuffer" GenBuffers, "deleteBuffer" DeleteBuffers;
    "createFramebuffer" GenFramebuffers, "deleteFramebuffer" DeleteFramebuffers;
    "createRenderbuffer" GenRenderbuffers, "deleteRenderbuffer" DeleteRenderbuffers;
    "createTexture" GenTextures, "deleteTexture" DeleteTextures;
    "createVertexArray" GenVertexArrays, "deleteVertexArray" DeleteVertexArrays;
};

/// Floats of a typed array or an ordinary array.
fn floats(a: &Args, i: usize) -> Vec<f32> {
    match a.bytes(i) {
        Some(b) if b.elem == Elem::F32 => unsafe { b.slice::<f32>().to_vec() },
        Some(b) if b.elem == Elem::F64 => unsafe { b.slice::<f64>().iter().map(|v| *v as f32).collect() },
        _ => {
            let v = a.get(i);
            (0..js::to_f64(js::get(v, "length")).max(0.0) as u32).map(|k| js::to_f64(js::index(v, k)) as f32).collect()
        }
    }
}
macro_rules! vectors {
    ($($js:literal $f:ident $n:literal;)*) => {
        &[$(($js, |a| {
            enter(a);
            let v = floats(a, 1);
            unsafe { (g().$f)(loc(a), (v.len() / $n) as i32, v.as_ptr()) };
            Ok(js::undefined())
        })),*]
    };
}
macro_rules! int_vectors {
    ($($js:literal $f:ident $n:literal;)*) => {
        &[$(($js, |a| {
            enter(a);
            let v: Vec<i32> = floats(a, 1).iter().map(|v| *v as i32).collect();
            unsafe { (g().$f)(loc(a), (v.len() / $n) as i32, v.as_ptr()) };
            Ok(js::undefined())
        })),*]
    };
}
macro_rules! matrices {
    ($($js:literal $f:ident $n:literal;)*) => {
        &[$(($js, |a| {
            enter(a);
            let v = floats(a, 2);
            unsafe { (g().$f)(loc(a), (v.len() / $n) as i32, a.b(1) as u8, v.as_ptr()) };
            Ok(js::undefined())
        })),*]
    };
}
const VECTORS: &[Entry] = vectors! { "uniform1fv" Uniform1fv 1; "uniform2fv" Uniform2fv 2; "uniform3fv" Uniform3fv 3; "uniform4fv" Uniform4fv 4; };
const INT_VECTORS: &[Entry] = int_vectors! { "uniform1iv" Uniform1iv 1; "uniform2iv" Uniform2iv 2; "uniform3iv" Uniform3iv 3; "uniform4iv" Uniform4iv 4; };
const MATRICES: &[Entry] = matrices! { "uniformMatrix2fv" UniformMatrix2fv 4; "uniformMatrix3fv" UniformMatrix3fv 9; "uniformMatrix4fv" UniformMatrix4fv 16; };

/// Pointer for upload calls: typed array, or an offset into a bound buffer, or null.
fn pixels(a: &Args, i: usize) -> *const u8 {
    match a.bytes(i) {
        Some(b) => b.ptr,
        None if a.is_nullish(i) => std::ptr::null(),
        None => a.f(i) as usize as *const u8,
    }
}
/// A canvas as WebGL wants it: colours without premultiplied alpha unless asked otherwise.
fn picture(a: &Args, id: usize, f: impl FnOnce(i32, i32, *const u8)) {
    let (flip, pre) = with_context(a, |c| (c.flip, c.premultiply)).unwrap_or_default();
    let big = canvas::with_pixels(id, |w, h, p| {
        let mut b = p.to_vec();
        if !pre {
            for q in b.chunks_exact_mut(4).filter(|q| q[3] != 0 && q[3] != 255) {
                let k = q[3] as u32;
                q[..3].iter_mut().for_each(|c| *c = ((*c as u32 * 255 + k / 2) / k).min(255) as u8);
            }
        }
        if flip {
            b = b.chunks_exact(w as usize * 4).rev().flat_map(|r| r.iter().copied()).collect();
        }
        f(w as i32, h as i32, b.as_ptr());
        w * h > 2_000_000
    });
    if big == Some(true) {
        // Screen-sized pictures are drawn once and then only live in the texture
        canvas::drop_pixels(id);
    }
}

const SPECIAL: &[Entry] = &[
    ("createProgram", |a| {
        enter(a);
        Ok(js::number(unsafe { (g().CreateProgram)() } as f64))
    }),
    ("createShader", |a| {
        enter(a);
        Ok(js::number(unsafe { (g().CreateShader)(a.u(0)) } as f64))
    }),
    ("shaderSource", |a| {
        enter(a);
        let s = cstr(a.s(1).trim_start().to_string());
        unsafe { (g().ShaderSource)(a.u(0), 1, &s.as_ptr(), std::ptr::null()) };
        Ok(js::undefined())
    }),
    ("getShaderParameter", |a| {
        enter(a);
        let mut v = 0;
        unsafe { (g().GetShaderiv)(a.u(0), a.u(1), &mut v) };
        Ok(if a.u(1) == 0x8B4F { js::number(v as f64) } else { js::boolean(v != 0) })
    }),
    ("getProgramParameter", |a| {
        enter(a);
        let mut v = 0;
        unsafe { (g().GetProgramiv)(a.u(0), a.u(1), &mut v) };
        // LINK_STATUS, DELETE_STATUS, VALIDATE_STATUS are booleans, the rest are counts
        Ok(if matches!(a.u(1), 0x8B80 | 0x8B82 | 0x8B83) { js::boolean(v != 0) } else { js::number(v as f64) })
    }),
    ("getShaderInfoLog", |a| {
        enter(a);
        Ok(js::string(&info(|n, l, p| unsafe { (g().GetShaderInfoLog)(a.u(0), n, l, p) })))
    }),
    ("getProgramInfoLog", |a| {
        enter(a);
        Ok(js::string(&info(|n, l, p| unsafe { (g().GetProgramInfoLog)(a.u(0), n, l, p) })))
    }),
    ("getActiveUniform", |a| {
        enter(a);
        active(a, g().GetActiveUniform)
    }),
    ("getActiveAttrib", |a| {
        enter(a);
        active(a, g().GetActiveAttrib)
    }),
    ("getAttribLocation", |a| {
        enter(a);
        Ok(js::number(unsafe { (g().GetAttribLocation)(a.u(0), cstr(a.s(1)).as_ptr()) } as f64))
    }),
    ("getUniformLocation", |a| {
        enter(a);
        let l = unsafe { (g().GetUniformLocation)(a.u(0), cstr(a.s(1)).as_ptr()) };
        Ok(if l < 0 { js::null() } else { js::number(l as f64 + 1.0) })
    }),
    ("getUniformBlockIndex", |a| {
        enter(a);
        Ok(js::number(unsafe { (g().GetUniformBlockIndex)(a.u(0), cstr(a.s(1)).as_ptr()) } as f64))
    }),
    ("bindAttribLocation", |a| {
        enter(a);
        unsafe { (g().BindAttribLocation)(a.u(0), a.u(1), cstr(a.s(2)).as_ptr()) };
        Ok(js::undefined())
    }),
    ("getError", |a| {
        enter(a);
        Ok(js::number(unsafe { (g().GetError)() } as f64))
    }),
    ("isEnabled", |a| {
        enter(a);
        Ok(js::boolean(unsafe { (g().IsEnabled)(a.u(0)) } != 0))
    }),
    ("checkFramebufferStatus", |a| {
        enter(a);
        Ok(js::number(unsafe { (g().CheckFramebufferStatus)(a.u(0)) } as f64))
    }),
    ("getParameter", |a| {
        enter(a);
        if matches!(a.u(0), 0x1F00..=0x1F03 | 0x8B8C) {
            let s = unsafe { (g().GetString)(a.u(0)) };
            return Ok(if s.is_null() { js::null() } else { js::string(&unsafe { CStr::from_ptr(s) }.to_string_lossy()) });
        }
        let mut v = [0f32; 16];
        unsafe { (g().GetFloatv)(a.u(0), v.as_mut_ptr()) };
        Ok(js::number(v[0] as f64))
    }),
    ("drawBuffers", |a| {
        enter(a);
        let v: Vec<u32> = floats(a, 0).iter().map(|v| *v as u32).collect();
        unsafe { (g().DrawBuffers)(v.len() as i32, v.as_ptr()) };
        Ok(js::undefined())
    }),
    // bufferData(target, size or data, usage)
    ("bufferData", |a| {
        enter(a);
        match a.bytes(1) {
            Some(b) => unsafe { (g().BufferData)(a.u(0), b.len as isize, b.ptr, a.u(2)) },
            None => unsafe { (g().BufferData)(a.u(0), a.f(1) as isize, std::ptr::null(), a.u(2)) },
        }
        Ok(js::undefined())
    }),
    ("bufferSubData", |a| {
        enter(a);
        if let Some(b) = a.bytes(2) {
            unsafe { (g().BufferSubData)(a.u(0), a.f(1) as isize, b.len as isize, b.ptr) };
        }
        Ok(js::undefined())
    }),
    ("getBufferSubData", |a| {
        enter(a);
        if let Some(b) = a.bytes(2) {
            unsafe {
                let p = (g().MapBufferRange)(a.u(0), a.f(1) as isize, b.len as isize, 1);
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(p, b.ptr, b.len);
                    (g().UnmapBuffer)(a.u(0));
                }
            }
        }
        Ok(js::undefined())
    }),
    ("readPixels", |a| {
        enter(a);
        let p = pixels(a, 6) as *mut u8;
        unsafe { (g().ReadPixels)(a.i(0), a.i(1), a.i(2), a.i(3), a.u(4), a.u(5), p) };
        Ok(js::undefined())
    }),
    ("pixelStorei", |a| {
        enter(a);
        match a.u(0) {
            0x9240 => drop(with_context(a, |c| c.flip = a.b(1))),
            0x9241 => drop(with_context(a, |c| c.premultiply = a.b(1))),
            0x9243 => {}
            k => unsafe { (g().PixelStorei)(k, a.i(1)) },
        }
        Ok(js::undefined())
    }),
    ("_texImage2D", |a| {
        enter(a);
        unsafe { (g().TexImage2D)(a.u(0), a.i(1), a.i(2), a.i(3), a.i(4), a.i(5), a.u(6), a.u(7), pixels(a, 8)) };
        Ok(js::undefined())
    }),
    ("_texSubImage2D", |a| {
        enter(a);
        unsafe { (g().TexSubImage2D)(a.u(0), a.i(1), a.i(2), a.i(3), a.i(4), a.i(5), a.u(6), a.u(7), pixels(a, 8)) };
        Ok(js::undefined())
    }),
    ("texImage3D", |a| {
        enter(a);
        unsafe { (g().TexImage3D)(a.u(0), a.i(1), a.i(2), a.i(3), a.i(4), a.i(5), a.i(6), a.u(7), a.u(8), pixels(a, 9)) };
        Ok(js::undefined())
    }),
    ("texSubImage3D", |a| {
        enter(a);
        unsafe { (g().TexSubImage3D)(a.u(0), a.i(1), a.i(2), a.i(3), a.i(4), a.i(5), a.i(6), a.i(7), a.u(8), a.u(9), pixels(a, 10)) };
        Ok(js::undefined())
    }),
    // _texCanvas(target, level, internal format, format, type, canvas)
    ("_texCanvas", |a| {
        enter(a);
        picture(a, a.u(5) as usize, |w, h, p| unsafe { (g().TexImage2D)(a.u(0), a.i(1), a.i(2), w, h, 0, a.u(3), a.u(4), p) });
        Ok(js::undefined())
    }),
    // _texSubCanvas(target, level, x, y, format, type, canvas)
    ("_texSubCanvas", |a| {
        enter(a);
        picture(a, a.u(6) as usize, |w, h, p| unsafe { (g().TexSubImage2D)(a.u(0), a.i(1), a.i(2), a.i(3), w, h, a.u(4), a.u(5), p) });
        Ok(js::undefined())
    }),
];

type GetActive = unsafe extern "system" fn(u32, u32, i32, *mut i32, *mut i32, *mut u32, *mut c_char);
fn active(a: &Args, f: GetActive) -> Result<Val, String> {
    let (mut b, mut n, mut size, mut kind) = ([0u8; 256], 0, 0, 0);
    unsafe { f(a.u(0), a.u(1), 256, &mut n, &mut size, &mut kind, b.as_mut_ptr() as _) };
    let o = js::object();
    js::set(o, "name", js::string(&String::from_utf8_lossy(&b[..n as usize])));
    js::set(o, "size", js::number(size as f64));
    js::set(o, "type", js::number(kind as f64));
    Ok(o)
}

/// Fills an object with all functions, bound to one context.
fn functions(a: &Args) -> Result<Val, String> {
    let (o, id) = (a.get(0), a.i(1));
    for (name, f) in [PLAIN, UNIFORMS, DRAWS, OBJECTS, VECTORS, INT_VECTORS, MATRICES, SPECIAL].concat() {
        js::set(o, name, js::function(name, f, id));
    }
    Ok(js::undefined())
}

pub fn install(n: Val) {
    js::set(n, "glNew", js::function("glNew", create, 0));
    js::set(n, "glShow", js::function("glShow", show, 0));
    js::set(n, "glFunctions", js::function("glFunctions", functions, 0));
}

pub fn in_use() -> bool {
    PAGE.with_borrow(|p| p.is_some())
}
