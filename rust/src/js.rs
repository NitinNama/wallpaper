//! A small, engine-neutral JavaScript interface.
//!
//! Two engines sit behind it:
//! * **Chakra**, the engine that ships with Windows (`Chakra.dll`). It has a JIT, costs no download and little memory.
//! * **QuickJS**, compiled into the program. It is an interpreter, so it is slower, but it is always there and knows modern syntax.
//!
//! A page starts on Chakra when that is possible and moves to QuickJS when a script uses syntax Chakra cannot parse.
//!
//! `Val` is a borrowed handle: it is valid until the native call (or the surrounding `scope`) ends. Use `Root` to keep a value.

use std::cell::Cell;
use std::ffi::c_void;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Engine {
    Chakra,
    Quick,
}

/// Same layout as QuickJS' `JSValue`. Chakra only uses `u` (a garbage-collected reference).
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(C)]
pub struct Val {
    pub u: u64,
    pub tag: i64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Undefined,
    Null,
    Number,
    String,
    Bool,
    Object,
    Function,
}

/// Element type of a typed array, as far as the host needs to tell them apart.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Elem {
    U8,
    U16,
    I32,
    U32,
    F32,
    F64,
    Other,
}

/// Raw memory of a typed array or array buffer.
#[derive(Clone, Copy)]
pub struct Bytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub elem: Elem,
}

impl Bytes {
    /// # Safety
    /// The memory belongs to the engine. Do not run JavaScript while the slice is alive.
    pub unsafe fn slice<'a, T>(&self) -> &'a mut [T] {
        if self.len == 0 {
            return &mut [];
        }
        unsafe { std::slice::from_raw_parts_mut(self.ptr as *mut T, self.len / size_of::<T>()) }
    }
}

pub type Native = fn(&Args) -> Result<Val, String>;

pub struct Args<'a> {
    /// Free number given when the function was created (e.g. the index of a WebGL context).
    pub data: i32,
    pub a: &'a [Val],
}

impl Args<'_> {
    pub fn len(&self) -> usize {
        self.a.len()
    }
    pub fn get(&self, i: usize) -> Val {
        self.a.get(i).copied().unwrap_or_else(undefined)
    }
    pub fn f(&self, i: usize) -> f64 {
        self.a.get(i).map_or(0.0, |v| to_f64(*v))
    }
    pub fn f32(&self, i: usize) -> f32 {
        self.f(i) as f32
    }
    /// Like `ToInt32`: numbers above 2^31 wrap, NaN becomes 0.
    pub fn i(&self, i: usize) -> i32 {
        let v = self.f(i);
        if v.is_finite() { v as i64 as i32 } else { 0 }
    }
    pub fn u(&self, i: usize) -> u32 {
        self.i(i) as u32
    }
    pub fn b(&self, i: usize) -> bool {
        self.a.get(i).is_some_and(|v| to_bool(*v))
    }
    pub fn s(&self, i: usize) -> String {
        self.a.get(i).map(|v| to_string(*v)).unwrap_or_default()
    }
    pub fn bytes(&self, i: usize) -> Option<Bytes> {
        self.a.get(i).and_then(|v| bytes(*v))
    }
    pub fn is_nullish(&self, i: usize) -> bool {
        self.a.get(i).is_none_or(|v| matches!(kind(*v), Kind::Undefined | Kind::Null))
    }
}

thread_local! {
    static ENGINE: Cell<Engine> = const { Cell::new(Engine::Quick) };
}

pub fn engine() -> Engine {
    ENGINE.get()
}

macro_rules! dispatch {
    ($($(#[$m:meta])* fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $($(#[$m])* pub fn $name($($arg: $ty),*) $(-> $ret)? {
            match ENGINE.get() {
                Engine::Chakra => chakra::$name($($arg),*),
                Engine::Quick => quick::$name($($arg),*),
            }
        })*
    };
}

dispatch! {
    /// Runs a script in the global scope.
    fn eval(src: &str, name: &str) -> Result<Val, String>;
    fn global() -> Val;
    fn undefined() -> Val;
    fn null() -> Val;
    fn boolean(v: bool) -> Val;
    fn number(v: f64) -> Val;
    fn string(v: &str) -> Val;
    fn object() -> Val;
    fn get(obj: Val, name: &str) -> Val;
    fn set(obj: Val, name: &str, v: Val);
    fn index(obj: Val, i: u32) -> Val;
    fn kind(v: Val) -> Kind;
    fn to_f64(v: Val) -> f64;
    fn to_bool(v: Val) -> bool;
    fn to_string(v: Val) -> String;
    fn bytes(v: Val) -> Option<Bytes>;
    fn function(name: &str, f: Native, data: i32) -> Val;
    fn call(f: Val, this: Val, args: &[Val]) -> Result<Val, String>;
    /// Runs pending promise callbacks.
    fn run_jobs();
    fn collect_garbage();
    /// Bytes the engine currently holds.
    fn memory() -> usize;
    fn close();
}

/// Starts an engine for the current thread. Falls back to QuickJS when Chakra is not available.
pub fn open(want: Engine) -> Engine {
    let e = if want == Engine::Chakra && chakra::open() { Engine::Chakra } else { Engine::Quick };
    ENGINE.set(e);
    if e == Engine::Quick {
        quick::open();
    }
    e
}

/// Releases handles created inside. Needed around host code that is not itself called from JavaScript.
pub fn scope<R>(f: impl FnOnce() -> R) -> R {
    let mark = if engine() == Engine::Quick { quick::mark() } else { 0 };
    let r = f();
    if engine() == Engine::Quick {
        quick::release(mark);
    }
    r
}

/// A value that stays alive until it is dropped.
pub struct Root(Val);

impl Root {
    pub fn new(v: Val) -> Self {
        match engine() {
            Engine::Chakra => chakra::add_ref(v),
            Engine::Quick => quick::add_ref(v),
        }
        Root(v)
    }
    pub fn val(&self) -> Val {
        self.0
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        match engine() {
            Engine::Chakra => chakra::release_ref(self.0),
            Engine::Quick => quick::release_ref(self.0),
        }
    }
}

type FnState = (Native, i32);

fn leak_state(f: Native, data: i32) -> *mut c_void {
    // Functions live as long as the page. The few bytes per function are not worth tracking.
    Box::into_raw(Box::new((f, data))) as *mut c_void
}

mod chakra {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{PCSTR, w};

    type R = *mut c_void;
    type E = i32;

    macro_rules! api {
        ($($name:ident($($t:ty),*);)*) => {
            #[allow(non_snake_case)]
            struct Api { $($name: unsafe extern "system" fn($($t),*) -> E,)* }
            fn load() -> Option<Api> {
                unsafe {
                    let m = LoadLibraryExW(w!("Chakra.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                    $(#[allow(non_snake_case)] let $name = GetProcAddress(m, PCSTR(concat!(stringify!($name), "\0").as_ptr()))?;)*
                    Some(Api { $($name: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($t),*) -> E>($name),)* })
                }
            }
        };
    }

    api! {
        JsCreateRuntime(i32, *const c_void, *mut R);
        JsDisposeRuntime(R);
        JsCreateContext(R, *mut R);
        JsSetCurrentContext(R);
        JsRunScript(*const u16, usize, *const u16, *mut R);
        JsGetAndClearException(*mut R);
        JsSetException(R);
        JsCreateError(R, *mut R);
        JsConvertValueToString(R, *mut R);
        JsConvertValueToNumber(R, *mut R);
        JsConvertValueToBoolean(R, *mut R);
        JsStringToPointer(R, *mut *const u16, *mut usize);
        JsPointerToString(*const u16, usize, *mut R);
        JsGetGlobalObject(*mut R);
        JsGetUndefinedValue(*mut R);
        JsGetNullValue(*mut R);
        JsBoolToBoolean(u8, *mut R);
        JsBooleanToBool(R, *mut u8);
        JsDoubleToNumber(f64, *mut R);
        JsNumberToDouble(R, *mut f64);
        JsCreateObject(*mut R);
        JsCreateFunction(*const c_void, *mut c_void, *mut R);
        JsCallFunction(R, *const R, u16, *mut R);
        JsGetPropertyIdFromName(*const u16, *mut R);
        JsGetProperty(R, R, *mut R);
        JsSetProperty(R, R, R, u8);
        JsGetIndexedProperty(R, R, *mut R);
        JsGetValueType(R, *mut i32);
        JsGetTypedArrayStorage(R, *mut *mut u8, *mut u32, *mut i32, *mut i32);
        JsGetArrayBufferStorage(R, *mut *mut u8, *mut u32);
        JsSetPromiseContinuationCallback(*const c_void, *mut c_void);
        JsAddRef(R, *mut u32);
        JsRelease(R, *mut u32);
        JsCollectGarbage(R);
        JsGetRuntimeMemoryUsage(R, *mut usize);
    }

    static API: OnceLock<Option<Api>> = OnceLock::new();

    #[derive(Default)]
    struct State {
        rt: usize,
        undef: usize,
        null: usize,
        global: usize,
        jobs: std::collections::VecDeque<usize>,
        names: HashMap<String, usize>,
        cookie: usize,
    }

    thread_local! {
        static ST: RefCell<State> = RefCell::default();
    }

    fn api() -> &'static Api {
        API.get().and_then(|a| a.as_ref()).expect("Chakra is loaded")
    }
    fn v(r: R) -> Val {
        Val { u: r as usize as u64, tag: 0 }
    }
    fn r(v: Val) -> R {
        v.u as usize as R
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    /// Calls an API function that returns a value through its last parameter.
    fn out(f: impl FnOnce(*mut R) -> E) -> R {
        let mut p: R = std::ptr::null_mut();
        if f(&mut p) != 0 || p.is_null() { ST.with_borrow(|s| s.undef as R) } else { p }
    }

    pub fn open() -> bool {
        let Some(a) = API.get_or_init(load) else { return false };
        unsafe {
            let (mut rt, mut cx) = (std::ptr::null_mut(), std::ptr::null_mut());
            // 1 = no background threads: fewer stacks and heaps, the wallpaper thread has time enough
            if (a.JsCreateRuntime)(1, std::ptr::null(), &mut rt) != 0 {
                return false;
            }
            if (a.JsCreateContext)(rt, &mut cx) != 0 || (a.JsSetCurrentContext)(cx) != 0 {
                (a.JsDisposeRuntime)(rt);
                return false;
            }
            let (mut u, mut n, mut g) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            (a.JsGetUndefinedValue)(&mut u);
            (a.JsGetNullValue)(&mut n);
            (a.JsGetGlobalObject)(&mut g);
            (a.JsSetPromiseContinuationCallback)(promise as *const c_void, std::ptr::null_mut());
            ST.set(State { rt: rt as usize, undef: u as usize, null: n as usize, global: g as usize, ..Default::default() });
        }
        true
    }

    pub fn close() {
        let s = ST.take();
        if s.rt != 0 {
            unsafe {
                (api().JsSetCurrentContext)(std::ptr::null_mut());
                (api().JsDisposeRuntime)(s.rt as R);
            }
        }
    }

    unsafe extern "system" fn promise(task: R, _: *mut c_void) {
        unsafe { (api().JsAddRef)(task, std::ptr::null_mut()) };
        ST.with_borrow_mut(|s| s.jobs.push_back(task as usize));
    }

    pub fn run_jobs() {
        while let Some(t) = ST.with_borrow_mut(|s| s.jobs.pop_front()) {
            if let Err(e) = call(v(t as R), undefined(), &[]) {
                crate::log(&format!("promise: {e}"));
            }
            unsafe { (api().JsRelease)(t as R, std::ptr::null_mut()) };
        }
    }

    fn take_error() -> String {
        unsafe {
            let mut e: R = std::ptr::null_mut();
            if (api().JsGetAndClearException)(&mut e) != 0 || e.is_null() {
                return "unknown error".into();
            }
            let msg = to_string(v(e));
            let stack = if kind(v(e)) == Kind::Object { get(v(e), "stack") } else { undefined() };
            match kind(stack) {
                Kind::String => to_string(stack),
                _ => msg,
            }
        }
    }

    pub fn eval(src: &str, name: &str) -> Result<Val, String> {
        let (s, n) = (wide(src), wide(name));
        let cookie = ST.with_borrow_mut(|s| {
            s.cookie += 1;
            s.cookie
        });
        let mut p: R = std::ptr::null_mut();
        let e = unsafe { (api().JsRunScript)(s.as_ptr(), cookie, n.as_ptr(), &mut p) };
        match e {
            0 => Ok(if p.is_null() { undefined() } else { v(p) }),
            // JsErrorScriptCompile
            0x30002 => Err(format!("SyntaxError in {name}: {}", take_error())),
            _ => Err(format!("{name}: {}", take_error())),
        }
    }

    pub fn global() -> Val {
        v(ST.with_borrow(|s| s.global) as R)
    }
    pub fn undefined() -> Val {
        v(ST.with_borrow(|s| s.undef) as R)
    }
    pub fn null() -> Val {
        v(ST.with_borrow(|s| s.null) as R)
    }
    pub fn boolean(b: bool) -> Val {
        v(out(|p| unsafe { (api().JsBoolToBoolean)(b as u8, p) }))
    }
    pub fn number(n: f64) -> Val {
        v(out(|p| unsafe { (api().JsDoubleToNumber)(n, p) }))
    }
    pub fn string(s: &str) -> Val {
        let w: Vec<u16> = s.encode_utf16().collect();
        v(out(|p| unsafe { (api().JsPointerToString)(w.as_ptr(), w.len(), p) }))
    }
    pub fn object() -> Val {
        v(out(|p| unsafe { (api().JsCreateObject)(p) }))
    }

    fn prop(name: &str) -> R {
        if let Some(p) = ST.with_borrow(|s| s.names.get(name).copied()) {
            return p as R;
        }
        let w = wide(name);
        let p = out(|p| unsafe { (api().JsGetPropertyIdFromName)(w.as_ptr(), p) });
        unsafe { (api().JsAddRef)(p, std::ptr::null_mut()) };
        ST.with_borrow_mut(|s| s.names.insert(name.into(), p as usize));
        p
    }
    pub fn get(o: Val, name: &str) -> Val {
        let id = prop(name);
        v(out(|p| unsafe { (api().JsGetProperty)(r(o), id, p) }))
    }
    pub fn set(o: Val, name: &str, x: Val) {
        unsafe { (api().JsSetProperty)(r(o), prop(name), r(x), 1) };
    }
    pub fn index(o: Val, i: u32) -> Val {
        let n = number(i as f64);
        v(out(|p| unsafe { (api().JsGetIndexedProperty)(r(o), r(n), p) }))
    }
    pub fn kind(x: Val) -> Kind {
        let mut t = 0;
        unsafe { (api().JsGetValueType)(r(x), &mut t) };
        match t {
            0 => Kind::Undefined,
            1 => Kind::Null,
            2 => Kind::Number,
            3 => Kind::String,
            4 => Kind::Bool,
            6 => Kind::Function,
            _ => Kind::Object,
        }
    }
    pub fn to_f64(x: Val) -> f64 {
        let mut d = 0.0;
        unsafe {
            if (api().JsNumberToDouble)(r(x), &mut d) != 0 {
                let n = out(|p| (api().JsConvertValueToNumber)(r(x), p));
                if (api().JsNumberToDouble)(n, &mut d) != 0 {
                    let mut e = std::ptr::null_mut();
                    (api().JsGetAndClearException)(&mut e);
                    return f64::NAN;
                }
            }
        }
        d
    }
    pub fn to_bool(x: Val) -> bool {
        let mut b = 0u8;
        let q = out(|p| unsafe { (api().JsConvertValueToBoolean)(r(x), p) });
        unsafe { (api().JsBooleanToBool)(q, &mut b) };
        b != 0
    }
    pub fn to_string(x: Val) -> String {
        unsafe {
            let (mut p, mut n) = (std::ptr::null(), 0);
            if (api().JsStringToPointer)(r(x), &mut p, &mut n) != 0 {
                let s = out(|q| (api().JsConvertValueToString)(r(x), q));
                if (api().JsStringToPointer)(s, &mut p, &mut n) != 0 {
                    let mut e = std::ptr::null_mut();
                    (api().JsGetAndClearException)(&mut e);
                    return String::new();
                }
            }
            if n == 0 { String::new() } else { String::from_utf16_lossy(std::slice::from_raw_parts(p, n)) }
        }
    }
    pub fn bytes(x: Val) -> Option<Bytes> {
        let mut t = 0;
        unsafe {
            (api().JsGetValueType)(r(x), &mut t);
            let (mut p, mut n, mut k, mut sz) = (std::ptr::null_mut(), 0u32, 0, 0);
            match t {
                10 => ((api().JsGetArrayBufferStorage)(r(x), &mut p, &mut n) == 0).then_some(Bytes { ptr: p, len: n as usize, elem: Elem::Other }),
                11 => ((api().JsGetTypedArrayStorage)(r(x), &mut p, &mut n, &mut k, &mut sz) == 0).then(|| Bytes {
                    ptr: p,
                    len: n as usize,
                    elem: match k {
                        0..=2 => Elem::U8,
                        4 => Elem::U16,
                        5 => Elem::I32,
                        6 => Elem::U32,
                        7 => Elem::F32,
                        8 => Elem::F64,
                        _ => Elem::Other,
                    },
                }),
                _ => None,
            }
        }
    }

    unsafe extern "system" fn trampoline(_: R, _: u8, args: *const R, n: u16, state: *mut c_void) -> R {
        let (f, data) = unsafe { *(state as *const FnState) };
        let raw = unsafe { std::slice::from_raw_parts(args, n as usize) };
        let mut buf = [Val { u: 0, tag: 0 }; 24];
        let n = (raw.len() - 1).min(buf.len());
        for i in 0..n {
            buf[i] = v(raw[i + 1]);
        }
        match f(&Args { data, a: &buf[..n] }) {
            Ok(x) => r(x),
            Err(e) => {
                let m = string(&e);
                let err = out(|p| unsafe { (api().JsCreateError)(r(m), p) });
                unsafe { (api().JsSetException)(err) };
                r(undefined())
            }
        }
    }

    pub fn function(_: &str, f: Native, data: i32) -> Val {
        let st = leak_state(f, data);
        v(out(|p| unsafe { (api().JsCreateFunction)(trampoline as *const c_void, st, p) }))
    }

    pub fn call(f: Val, this: Val, args: &[Val]) -> Result<Val, String> {
        let mut a = [std::ptr::null_mut(); 16];
        a[0] = r(this);
        for (i, x) in args.iter().enumerate() {
            a[i + 1] = r(*x);
        }
        let mut p: R = std::ptr::null_mut();
        let e = unsafe { (api().JsCallFunction)(r(f), a.as_ptr(), args.len() as u16 + 1, &mut p) };
        if e != 0 { Err(take_error()) } else { Ok(if p.is_null() { undefined() } else { v(p) }) }
    }

    pub fn add_ref(x: Val) {
        unsafe { (api().JsAddRef)(r(x), std::ptr::null_mut()) };
    }
    pub fn release_ref(x: Val) {
        if ST.with_borrow(|s| s.rt) != 0 {
            unsafe { (api().JsRelease)(r(x), std::ptr::null_mut()) };
        }
    }
    pub fn collect_garbage() {
        unsafe { (api().JsCollectGarbage)(ST.with_borrow(|s| s.rt) as R) };
    }
    pub fn memory() -> usize {
        let mut n = 0;
        unsafe { (api().JsGetRuntimeMemoryUsage)(ST.with_borrow(|s| s.rt) as R, &mut n) };
        n
    }
}

mod quick {
    use super::*;
    use rquickjs_sys as q;
    use std::cell::RefCell;
    use std::ffi::CString;
    use std::os::raw::c_int;

    thread_local! {
        static RT: Cell<*mut q::JSRuntime> = const { Cell::new(std::ptr::null_mut()) };
        static CX: Cell<*mut q::JSContext> = const { Cell::new(std::ptr::null_mut()) };
        /// Values owned by the current scope, freed when it ends.
        static OWNED: RefCell<Vec<q::JSValue>> = const { RefCell::new(Vec::new()) };
    }

    fn cx() -> *mut q::JSContext {
        CX.get()
    }
    fn j(v: Val) -> q::JSValue {
        const { assert!(size_of::<Val>() == size_of::<q::JSValue>()) };
        unsafe { std::mem::transmute(v) }
    }
    fn borrowed(v: q::JSValue) -> Val {
        unsafe { std::mem::transmute(v) }
    }
    fn own(v: q::JSValue) -> Val {
        OWNED.with_borrow_mut(|o| o.push(v));
        borrowed(v)
    }

    pub fn open() {
        unsafe {
            let rt = q::JS_NewRuntime();
            q::JS_SetMaxStackSize(rt, 900 * 1024);
            RT.set(rt);
            CX.set(q::JS_NewContext(rt));
        }
    }
    pub fn close() {
        release(0);
        unsafe {
            q::JS_FreeContext(CX.get());
            q::JS_RunGC(RT.get());
            q::JS_FreeRuntime(RT.get());
        }
        CX.set(std::ptr::null_mut());
        RT.set(std::ptr::null_mut());
    }
    pub fn mark() -> usize {
        OWNED.with_borrow(|o| o.len())
    }
    pub fn release(to: usize) {
        loop {
            let v = OWNED.with_borrow_mut(|o| if o.len() > to { o.pop() } else { None });
            let Some(v) = v else { return };
            unsafe { q::JS_FreeValue(cx(), v) };
        }
    }
    pub fn add_ref(v: Val) {
        unsafe { q::JS_DupValue(cx(), j(v)) };
    }
    pub fn release_ref(v: Val) {
        if !cx().is_null() {
            unsafe { q::JS_FreeValue(cx(), j(v)) };
        }
    }

    fn take_error() -> String {
        let e = own(unsafe { q::JS_GetException(cx()) });
        let (m, st) = (to_string(e), if kind(e) == Kind::Object { to_string(get(e, "stack")) } else { String::new() });
        if st.is_empty() || st == "undefined" { m } else { format!("{m}\n{st}") }
    }
    fn check(v: q::JSValue) -> Result<Val, String> {
        if unsafe { q::JS_IsException(v) } { Err(take_error()) } else { Ok(own(v)) }
    }

    pub fn eval(src: &str, name: &str) -> Result<Val, String> {
        let (s, n) = (CString::new(src.replace('\0', " ")).unwrap(), CString::new(name).unwrap_or_default());
        check(unsafe { q::JS_Eval(cx(), s.as_ptr(), s.as_bytes().len() as _, n.as_ptr(), q::JS_EVAL_TYPE_GLOBAL as c_int) }).map_err(|e| format!("{name}: {e}"))
    }
    pub fn global() -> Val {
        own(unsafe { q::JS_GetGlobalObject(cx()) })
    }
    pub fn undefined() -> Val {
        borrowed(q::JS_UNDEFINED)
    }
    pub fn null() -> Val {
        borrowed(q::JS_NULL)
    }
    pub fn boolean(b: bool) -> Val {
        borrowed(if b { q::JS_TRUE } else { q::JS_FALSE })
    }
    pub fn number(n: f64) -> Val {
        borrowed(q::JS_NewFloat64(n))
    }
    pub fn string(s: &str) -> Val {
        own(unsafe { q::JS_NewStringLen(cx(), s.as_ptr() as _, s.len() as _) })
    }
    pub fn object() -> Val {
        own(unsafe { q::JS_NewObject(cx()) })
    }
    pub fn get(o: Val, name: &str) -> Val {
        let n = CString::new(name).unwrap();
        let v = unsafe { q::JS_GetPropertyStr(cx(), j(o), n.as_ptr()) };
        if unsafe { q::JS_IsException(v) } {
            unsafe { q::JS_FreeValue(cx(), q::JS_GetException(cx())) };
            return undefined();
        }
        own(v)
    }
    pub fn set(o: Val, name: &str, x: Val) {
        let n = CString::new(name).unwrap();
        unsafe { q::JS_SetPropertyStr(cx(), j(o), n.as_ptr(), q::JS_DupValue(cx(), j(x))) };
    }
    pub fn index(o: Val, i: u32) -> Val {
        own(unsafe { q::JS_GetPropertyUint32(cx(), j(o), i) })
    }
    pub fn kind(v: Val) -> Kind {
        let x = j(v);
        unsafe {
            if q::JS_IsNumber(x) {
                Kind::Number
            } else if q::JS_IsString(x) {
                Kind::String
            } else if q::JS_IsUndefined(x) {
                Kind::Undefined
            } else if q::JS_IsNull(x) {
                Kind::Null
            } else if q::JS_IsBool(x) {
                Kind::Bool
            } else if q::JS_IsFunction(cx(), x) {
                Kind::Function
            } else {
                Kind::Object
            }
        }
    }
    pub fn to_f64(v: Val) -> f64 {
        let x = j(v);
        unsafe {
            if q::JS_IsInt(x) {
                return q::JS_VALUE_GET_INT(x) as f64;
            }
            let mut d = f64::NAN;
            if q::JS_ToFloat64(cx(), &mut d, x) != 0 {
                q::JS_FreeValue(cx(), q::JS_GetException(cx()));
                return f64::NAN;
            }
            d
        }
    }
    pub fn to_bool(v: Val) -> bool {
        unsafe { q::JS_ToBool(cx(), j(v)) > 0 }
    }
    pub fn to_string(v: Val) -> String {
        unsafe {
            let mut n = 0;
            let p = q::JS_ToCStringLen(cx(), &mut n, j(v));
            if p.is_null() {
                q::JS_FreeValue(cx(), q::JS_GetException(cx()));
                return String::new();
            }
            let s = String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, n)).into_owned();
            q::JS_FreeCString(cx(), p);
            s
        }
    }
    pub fn bytes(v: Val) -> Option<Bytes> {
        unsafe {
            let x = j(v);
            let k = q::JS_GetTypedArrayType(x);
            let mut n: q::size_t = 0;
            if k < 0 {
                if !q::JS_IsArrayBuffer(x) {
                    return None;
                }
                let ptr = q::JS_GetArrayBuffer(cx(), &mut n, x);
                return Some(Bytes { ptr, len: n as usize, elem: Elem::Other });
            }
            let (mut off, mut len, mut sz) = (0, 0, 0);
            let b = q::JS_GetTypedArrayBuffer(cx(), x, &mut off, &mut len, &mut sz);
            if q::JS_IsException(b) {
                q::JS_FreeValue(cx(), q::JS_GetException(cx()));
                return None;
            }
            let ptr = q::JS_GetArrayBuffer(cx(), &mut n, b);
            q::JS_FreeValue(cx(), b);
            Some(Bytes {
                ptr: ptr.wrapping_add(off as usize),
                len: len as usize,
                elem: match k {
                    0..=2 => Elem::U8,
                    4 => Elem::U16,
                    5 => Elem::I32,
                    6 => Elem::U32,
                    10 => Elem::F32,
                    11 => Elem::F64,
                    _ => Elem::Other,
                },
            })
        }
    }

    unsafe extern "C" fn trampoline(cx: *mut q::JSContext, _: q::JSValue, n: c_int, argv: *mut q::JSValue, _: c_int, data: *mut q::JSValue) -> q::JSValue {
        unsafe {
            let (mut lo, mut hi) = (0i32, 0i32);
            q::JS_ToInt32(cx, &mut lo, *data);
            q::JS_ToInt32(cx, &mut hi, *data.add(1));
            let (f, d) = *(((hi as u32 as u64) << 32 | lo as u32 as u64) as usize as *const FnState);
            let args = if n > 0 { std::slice::from_raw_parts(argv as *const Val, n as usize) } else { &[] };
            let m = mark();
            let ret = match f(&Args { data: d, a: args }) {
                Ok(v) => q::JS_DupValue(cx, j(v)),
                Err(e) => {
                    let e = CString::new(e.replace('\0', " ")).unwrap();
                    q::JS_ThrowPlainError(cx, c"%s".as_ptr(), e.as_ptr())
                }
            };
            release(m);
            ret
        }
    }
    pub fn function(_: &str, f: Native, data: i32) -> Val {
        let p = leak_state(f, data) as usize as u64;
        let mut d = [q::JS_MKVAL(q::JS_TAG_INT, p as u32 as i32), q::JS_MKVAL(q::JS_TAG_INT, (p >> 32) as u32 as i32)];
        own(unsafe { q::JS_NewCFunctionData(cx(), Some(trampoline), 0, 0, 2, d.as_mut_ptr()) })
    }
    pub fn call(f: Val, this: Val, args: &[Val]) -> Result<Val, String> {
        check(unsafe { q::JS_Call(cx(), j(f), j(this), args.len() as c_int, args.as_ptr() as *mut q::JSValue) })
    }
    pub fn run_jobs() {
        let mut c = std::ptr::null_mut();
        loop {
            match unsafe { q::JS_ExecutePendingJob(RT.get(), &mut c) } {
                0 => return,
                n if n < 0 => crate::log(&format!("promise: {}", take_error())),
                _ => {}
            }
        }
    }
    pub fn collect_garbage() {
        unsafe { q::JS_RunGC(RT.get()) };
    }
    pub fn memory() -> usize {
        unsafe {
            let mut m: q::JSMemoryUsage = std::mem::zeroed();
            q::JS_ComputeMemoryUsage(RT.get(), &mut m);
            m.malloc_size as usize
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(f: fn()) {
        for e in [Engine::Chakra, Engine::Quick] {
            assert_eq!(open(e), e);
            scope(f);
            close();
        }
    }

    #[test]
    fn values_cross_the_border() {
        both(|| {
            set(global(), "add", function("add", |a| Ok(number(a.f(0) + a.f(1) + a.data as f64)), 10));
            assert_eq!(to_f64(eval("add(1, 2)", "t").unwrap()), 13.0);
            assert_eq!(to_string(eval("'grün ' + 1.5", "t").unwrap()), "grün 1.5");
            let b = bytes(eval("new Float32Array([1, 2, 3]).subarray(1)", "t").unwrap()).unwrap();
            assert_eq!((b.elem, b.len), (Elem::F32, 8));
            assert_eq!(unsafe { b.slice::<f32>() }, [2.0, 3.0]);
            assert!(eval("nope()", "t").is_err());
            assert!(eval("let = ;", "t").unwrap_err().contains("SyntaxError"));
        });
    }

    #[test]
    fn native_errors_become_exceptions() {
        both(|| {
            set(global(), "bad", function("bad", |_| Err("kaputt".into()), 0));
            assert!(to_string(eval("try { bad() } catch (e) { String(e) }", "t").unwrap()).contains("kaputt"));
        });
    }

    #[test]
    fn promises_run() {
        both(|| {
            eval("var r = 0; Promise.resolve(4).then(x => { r = x; });", "t").unwrap();
            run_jobs();
            assert_eq!(to_f64(eval("r", "t").unwrap()), 4.0);
        });
    }
}
