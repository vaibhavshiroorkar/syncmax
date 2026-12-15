//! Native methods Kotlin calls directly, with no Flutter engine running
//! (a WorkManager job, or the debug self-test).

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use syncmax_fs::conformance;
use syncmax_fs::saf::{SafFs, SafOps};

use super::log;
use super::saf::JniSaf;

/// Run the Fs conformance suite on SAF, in a new folder inside `tree`.
/// Returns a one-line report and logs it under the tag "syncmax".
fn selftest(tree: &str) -> String {
    let started = Instant::now();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = format!("syncmax-selftest-{stamp}");
    let report = match JniSaf::new(tree).create("", &name, true) {
        Ok(base) if base == name => {
            let fs = SafFs::new(JniSaf::under(tree, &base));
            match conformance::run(&fs) {
                Ok(passed) => format!(
                    "selftest ok: {} of {} checks passed in {} ms, folder {base}",
                    passed.len(),
                    conformance::CHECKS.len(),
                    started.elapsed().as_millis()
                ),
                Err(e) => format!("selftest FAILED: {e} (folder {base})"),
            }
        }
        Ok(other) => format!("selftest FAILED: asked for folder {name}, got {other}"),
        Err(e) => format!("selftest FAILED: cannot make folder {name}: {e}"),
    };
    log(&report);
    report
}

/// `Native.selftest(tree: String): String` in Kotlin.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_syncmax_syncmax_Native_selftest<'a>(
    mut env: JNIEnv<'a>,
    _class: JClass<'a>,
    tree: JString<'a>,
) -> jstring {
    let report = match env.get_string(&tree) {
        Ok(t) => selftest(&String::from(t)),
        Err(e) => format!("selftest FAILED: bad tree argument: {e}"),
    };
    match env.new_string(report) {
        Ok(s) => s.into_raw(),
        Err(e) => {
            log(&format!("selftest: cannot return the report: {e}"));
            std::ptr::null_mut()
        }
    }
}
