//! Native methods Kotlin calls directly, with no Flutter engine running
//! (a WorkManager job, or the debug self-test).

use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jobjectArray, jstring};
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

/// One background sync of the home at `home`: the WorkManager job's work.
/// Never panics or throws across JNI; failures come back as "error: ...".
fn sync_once(home: &str, budget_secs: u32, connect_secs: u32) -> String {
    let run = || -> Result<String, String> {
        let app = crate::shared::app(Path::new(home)).map_err(|e| e.to_string())?;
        let r = app
            .sync_once(
                Duration::from_secs(budget_secs.into()),
                Duration::from_secs(connect_secs.into()),
            )
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "synced={} after {:.1} s: {}",
            r.synced, r.seconds, r.reason
        ))
    };
    match std::panic::catch_unwind(run) {
        Ok(Ok(report)) => report,
        Ok(Err(e)) => format!("error: {e}"),
        Err(_) => "error: the sync panicked (see logcat)".to_string(),
    }
}

/// `Native.syncOnce(home: String, budgetSecs: Int, connectSecs: Int): String`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_syncmax_syncmax_Native_syncOnce<'a>(
    mut env: JNIEnv<'a>,
    _class: JClass<'a>,
    home: JString<'a>,
    budget_secs: jint,
    connect_secs: jint,
) -> jstring {
    let report = match env.get_string(&home) {
        Ok(h) => sync_once(
            &String::from(h),
            budget_secs.max(1) as u32,
            connect_secs.max(1) as u32,
        ),
        Err(e) => format!("error: bad home argument: {e}"),
    };
    log(&format!("sync job: {report}"));
    match env.new_string(report) {
        Ok(s) => s.into_raw(),
        Err(e) => {
            log(&format!("sync job: cannot return the report: {e}"));
            std::ptr::null_mut()
        }
    }
}

/// The news since the last call (G5), for a job's notifications. A failure
/// is logged: the sync itself went as its report says.
fn new_notices(home: &str) -> Vec<String> {
    let news = || crate::shared::app(Path::new(home)).and_then(|app| app.new_notices());
    match std::panic::catch_unwind(news) {
        Ok(Ok(n)) => n
            .into_iter()
            .flat_map(|n| [n.tag, n.title, n.text])
            .collect(),
        Ok(Err(e)) => {
            log(&format!("notices: {e}"));
            Vec::new()
        }
        Err(_) => {
            log("notices: panicked (see logcat)");
            Vec::new()
        }
    }
}

/// `Native.newNotices(home: String): Array<String>`: tag, title and text of
/// each, one after the other.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_syncmax_syncmax_Native_newNotices<'a>(
    mut env: JNIEnv<'a>,
    _class: JClass<'a>,
    home: JString<'a>,
) -> jobjectArray {
    let mut answer = || -> jni::errors::Result<jobjectArray> {
        let home = String::from(env.get_string(&home)?);
        let parts = new_notices(&home);
        let out = env.new_object_array(parts.len() as i32, "java/lang/String", JObject::null())?;
        for (i, part) in parts.iter().enumerate() {
            let s = env.new_string(part)?;
            env.set_object_array_element(&out, i as i32, s)?;
        }
        Ok(out.into_raw())
    };
    answer().unwrap_or_else(|e| {
        log(&format!("notices: cannot return them: {e}"));
        std::ptr::null_mut()
    })
}

/// `Native.setConditions(home: String, bits: Int)`: what the phone is on
/// now (D29), packed by `Conditions.kt`: 1 mobile data, 2 metered, 4 on
/// battery. Kotlin calls it on every change, in the app and in a job.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_syncmax_syncmax_Native_setConditions<'a>(
    mut env: JNIEnv<'a>,
    _class: JClass<'a>,
    home: JString<'a>,
    bits: jint,
) {
    let home = match env.get_string(&home) {
        Ok(h) => String::from(h),
        Err(e) => {
            log(&format!("conditions: bad home argument: {e}"));
            return;
        }
    };
    let facts = syncmax_app::Facts::from_bits((bits & 0x7) as u8);
    let set = || crate::shared::app(Path::new(&home)).map(|app| app.set_conditions(facts));
    match std::panic::catch_unwind(set) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => log(&format!("conditions: {e}")),
        Err(_) => log("conditions: panicked (see logcat)"),
    }
}
