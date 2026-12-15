//! Android only: the Java side of the app, reached over JNI.
//!
//! The Kotlin `SafBridge` does single Storage Access Framework calls;
//! [`saf::JniSaf`] turns them into `SafOps`, and `syncmax-fs`'s `SafFs`
//! builds the file rules on top. The library is loaded twice in one process:
//! by Dart (dlopen, for the UI) and by Kotlin (`System.loadLibrary`, which
//! calls [`JNI_OnLoad`]). Both get the same copy, so the JavaVM saved here
//! serves the UI's calls too.

pub mod exports;
pub mod opener;
pub mod saf;

use std::ffi::{c_char, c_int, c_void, CString};
use std::io;
use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JString, JThrowable};
use jni::sys::{jint, JNI_VERSION_1_6};
use jni::{JNIEnv, JavaVM};

const BRIDGE_CLASS: &str = "dev/syncmax/syncmax/SafBridge";

static VM: OnceLock<JavaVM> = OnceLock::new();
/// Found in `JNI_OnLoad`: a thread Rust attaches later finds only system
/// classes by name, not the app's.
static BRIDGE: OnceLock<GlobalRef> = OnceLock::new();

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// Write a line to logcat under the tag "syncmax".
pub fn log(msg: &str) {
    const INFO: c_int = 4;
    let tag = c"syncmax";
    let text = CString::new(msg.replace('\0', " ")).expect("no NUL left");
    // SAFETY: both pointers are valid NUL-terminated strings for the call.
    unsafe {
        __android_log_write(INFO, tag.as_ptr(), text.as_ptr());
    }
}

/// Called by the JVM when Kotlin loads this library.
#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(raw: *mut jni::sys::JavaVM, _: *mut c_void) -> jint {
    // SAFETY: the JVM passes a valid JavaVM pointer that lives as long as
    // the process.
    match unsafe { JavaVM::from_raw(raw) } {
        Ok(vm) => {
            if let Err(e) = save_bridge_class(&vm) {
                log(&format!("JNI_OnLoad: SafBridge not found: {e}"));
            }
            let _ = VM.set(vm);
        }
        Err(e) => log(&format!("JNI_OnLoad: bad JavaVM: {e}")),
    }
    JNI_VERSION_1_6
}

fn save_bridge_class(vm: &JavaVM) -> jni::errors::Result<()> {
    let mut env = vm.get_env()?;
    let class = env.find_class(BRIDGE_CLASS)?;
    let global = env.new_global_ref(class)?;
    let _ = BRIDGE.set(global);
    Ok(())
}

/// An io::Error carried through `with_local_frame`, which wants an error
/// type that a JNI error converts into.
struct Fail(io::Error);

impl From<jni::errors::Error> for Fail {
    fn from(e: jni::errors::Error) -> Self {
        Fail(io::Error::other(format!("jni: {e}")))
    }
}

/// Run `f` with a JNI env and the SafBridge class, on this thread. Local
/// references die with the frame, so long-lived engine threads do not
/// pile them up. A Java exception becomes an io error (`NotFound` for
/// FileNotFoundException).
pub fn with_bridge<T>(
    f: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<T>,
) -> io::Result<T> {
    let (Some(vm), Some(bridge)) = (VM.get(), BRIDGE.get()) else {
        return Err(io::Error::other(
            "the Android side is not loaded (System.loadLibrary was not called)",
        ));
    };
    // Engine threads stay attached until they end; jni detaches them then.
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|e| io::Error::other(format!("jni attach: {e}")))?;
    let class: &JClass = bridge.as_obj().into();
    env.with_local_frame(32, |env| match f(env, class) {
        Ok(v) => Ok(v),
        Err(jni::errors::Error::JavaException) => Err(Fail(java_error(env))),
        Err(e) => Err(Fail::from(e)),
    })
    .map_err(|Fail(e)| e)
}

/// The pending Java exception, cleared, as an io error.
fn java_error(env: &mut JNIEnv) -> io::Error {
    let describe = |env: &mut JNIEnv| -> jni::errors::Result<(bool, String)> {
        let t: JThrowable = env.exception_occurred()?;
        env.exception_clear()?;
        let missing = env.is_instance_of(&t, "java/io/FileNotFoundException")?;
        let text = env
            .call_method(&t, "toString", "()Ljava/lang/String;", &[])?
            .l()?;
        let text: String = env.get_string(&JString::from(text))?.into();
        Ok((missing, text))
    };
    match describe(env) {
        Ok((true, text)) => io::Error::new(io::ErrorKind::NotFound, text),
        Ok((false, text)) => io::Error::other(text),
        Err(e) => {
            let _ = env.exception_clear();
            io::Error::other(format!("a Java exception, unreadable: {e}"))
        }
    }
}
