//! `SafOps` over the Kotlin `SafBridge`: one JNI call per provider call.

use std::fs::File;
use std::io::{self, BufReader};
use std::os::fd::FromRawFd;
use std::os::unix::fs::FileExt;

use jni::objects::{JLongArray, JObject, JObjectArray, JString, JValue};
use jni::JNIEnv;
use syncmax_fs::saf::{Node, SafOps};
use syncmax_fs::{ReadSeek, TempFile};

use super::with_bridge;

const OK: i32 = 0;
const EXISTS: i32 = 1;

/// A SAF tree (its URI), or a folder `base` inside it.
pub struct JniSaf {
    tree: String,
    base: String,
}

impl JniSaf {
    pub fn new(tree: &str) -> Self {
        Self::under(tree, "")
    }

    /// Paths are relative to folder `base` in the tree.
    pub fn under(tree: &str, base: &str) -> Self {
        Self {
            tree: tree.to_string(),
            base: base.to_string(),
        }
    }

    fn full(&self, path: &str) -> String {
        match (self.base.is_empty(), path.is_empty()) {
            (true, _) => path.to_string(),
            (false, true) => self.base.clone(),
            (false, false) => format!("{}/{path}", self.base),
        }
    }

    /// A tree path from Kotlin, back to one relative to `base`.
    fn local(&self, full: String) -> io::Result<String> {
        if self.base.is_empty() {
            return Ok(full);
        }
        full.strip_prefix(&format!("{}/", self.base))
            .map(str::to_string)
            .ok_or_else(|| io::Error::other(format!("{full} is outside {}", self.base)))
    }

    fn open_fd(&self, path: &str, mode: &str) -> io::Result<File> {
        let fd = with_bridge(|env, c| {
            let args = [
                s(env, &self.tree)?,
                s(env, &self.full(path))?,
                s(env, mode)?,
            ];
            env.call_static_method(
                c,
                "open",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
                &jv(&args),
            )?
            .i()
        })?;
        if fd < 0 {
            return Err(io::Error::new(io::ErrorKind::NotFound, path.to_string()));
        }
        // SAFETY: SafBridge.open detached this fd from its ParcelFileDescriptor,
        // so nothing else owns or closes it.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    /// Call a static `(String, String...)` method returning a String.
    fn call_str(&self, name: &str, sig: &str, rest: &[&str]) -> io::Result<String> {
        let full = with_bridge(|env, c| {
            let mut args = vec![s(env, &self.tree)?];
            for r in rest {
                args.push(s(env, r)?);
            }
            let out = env.call_static_method(c, name, sig, &jv(&args))?.l()?;
            string(env, out)
        })?;
        self.local(full)
    }
}

fn s<'a>(env: &mut JNIEnv<'a>, v: &str) -> jni::errors::Result<JObject<'a>> {
    Ok(env.new_string(v)?.into())
}

fn jv<'a, 'b>(objs: &'b [JObject<'a>]) -> Vec<JValue<'a, 'b>> {
    objs.iter().map(JValue::Object).collect()
}

fn string(env: &mut JNIEnv, o: JObject) -> jni::errors::Result<String> {
    Ok(env.get_string(&JString::from(o))?.into())
}

fn node(meta: &[i64]) -> Node {
    Node {
        dir: meta[0] == 1,
        size: meta[1].max(0) as u64,
        mtime: meta[2] * 1_000_000,
    }
}

fn longs(env: &mut JNIEnv, o: JObject) -> jni::errors::Result<Vec<i64>> {
    let arr = JLongArray::from(o);
    let n = env.get_array_length(&arr)? as usize;
    let mut buf = vec![0i64; n];
    env.get_long_array_region(&arr, 0, &mut buf)?;
    Ok(buf)
}

const SS: &str = "(Ljava/lang/String;Ljava/lang/String;)";

impl SafOps for JniSaf {
    fn stat(&self, path: &str) -> io::Result<Option<Node>> {
        let full = self.full(path);
        let meta = with_bridge(|env, c| {
            let args = [s(env, &self.tree)?, s(env, &full)?];
            let out = env
                .call_static_method(c, "stat", format!("{SS}[J"), &jv(&args))?
                .l()?;
            if out.is_null() {
                Ok(None)
            } else {
                longs(env, out).map(Some)
            }
        })?;
        Ok(meta.map(|m| node(&m)))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<(String, Node)>> {
        let full = self.full(dir);
        let got = with_bridge(|env, c| {
            let args = [s(env, &self.tree)?, s(env, &full)?];
            let out = env
                .call_static_method(c, "list", format!("{SS}[Ljava/lang/Object;"), &jv(&args))?
                .l()?;
            if out.is_null() {
                return Ok(None);
            }
            let pair = JObjectArray::from(out);
            let names = JObjectArray::from(env.get_object_array_element(&pair, 0)?);
            let meta = env.get_object_array_element(&pair, 1)?;
            let meta = longs(env, meta)?;
            let n = env.get_array_length(&names)?;
            let mut kids = Vec::with_capacity(n as usize);
            for i in 0..n {
                let name = env.get_object_array_element(&names, i)?;
                let name = string(env, name)?;
                let at = i as usize * 3;
                kids.push((name, node(&meta[at..at + 3])));
            }
            Ok(Some(kids))
        })?;
        got.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, dir.to_string()))
    }

    fn create(&self, dir: &str, name: &str, folder: bool) -> io::Result<String> {
        let full = self.full(dir);
        let made = with_bridge(|env, c| {
            let args = [s(env, &self.tree)?, s(env, &full)?, s(env, name)?];
            let mut vals = jv(&args);
            vals.push(JValue::Bool(folder.into()));
            let out = env
                .call_static_method(
                    c,
                    "create",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/String;",
                    &vals,
                )?
                .l()?;
            string(env, out)
        })?;
        self.local(made)
    }

    fn rename(&self, path: &str, name: &str) -> io::Result<String> {
        self.call_str(
            "rename",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[&self.full(path), name],
        )
    }

    fn move_to(&self, path: &str, to_dir: &str) -> io::Result<()> {
        let (from, to) = (self.full(path), self.full(to_dir));
        let code = with_bridge(|env, c| {
            let args = [s(env, &self.tree)?, s(env, &from)?, s(env, &to)?];
            env.call_static_method(
                c,
                "move",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
                &jv(&args),
            )?
            .i()
        })?;
        match code {
            OK => Ok(()),
            EXISTS => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{to_dir} has the name of {path}"),
            )),
            other => Err(io::Error::other(format!("SafBridge.move returned {other}"))),
        }
    }

    fn delete(&self, path: &str) -> io::Result<()> {
        let full = self.full(path);
        with_bridge(|env, c| {
            let args = [s(env, &self.tree)?, s(env, &full)?];
            env.call_static_method(c, "delete", format!("{SS}V"), &jv(&args))?
                .v()
        })
    }

    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        let f = self.open_fd(path, "r")?;
        Ok(Box::new(BufReader::with_capacity(256 * 1024, f)))
    }

    fn open_write(&self, path: &str) -> io::Result<Box<dyn TempFile>> {
        Ok(Box::new(FdFile(self.open_fd(path, "rw")?)))
    }
}

struct FdFile(File);

impl TempFile for FdFile {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.0.write_all_at(data, offset)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}
