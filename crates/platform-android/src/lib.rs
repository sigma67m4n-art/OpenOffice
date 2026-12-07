//! Android JNI bridge to `io.github.openoffice.MainActivity`:
//! - Launches Android's system file picker (`ACTION_OPEN_DOCUMENT`)
//! - Polls incoming files from `ACTION_VIEW`, `ACTION_SEND`, or the file picker
//! - Reads system dark mode, reduced motion, font scale, and safe-area insets
//!
//! Compiles as a harmless stub on desktop targets.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct IncomingFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct SystemPrefs {
    pub dark_mode: bool,
    pub reduced_motion: bool,
    pub font_scale: f32,
    pub top_inset: f32,
    pub bottom_inset: f32,
}

impl Default for SystemPrefs {
    fn default() -> Self {
        SystemPrefs {
            dark_mode: false,
            reduced_motion: false,
            font_scale: 1.0,
            top_inset: 0.0,
            bottom_inset: 0.0,
        }
    }
}

#[cfg(target_os = "android")]
mod imp {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicPtr, Ordering};

    use jni::objects::{JByteArray, JObject, JString, JValue};
    use jni::JavaVM;

    use super::{IncomingFile, SystemPrefs};

    static JAVA_VM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static ACTIVITY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    /// Stores the `JavaVM*` and global `Activity` reference provided by `AndroidApp`.
    pub fn init(vm: *mut c_void, activity: *mut c_void) {
        JAVA_VM.store(vm, Ordering::Release);
        ACTIVITY.store(activity, Ordering::Release);
    }

    pub fn data_dir() -> Option<PathBuf> {
        with_env("data_dir", |env, activity| {
            let dir = env
                .call_method(activity, "getFilesDir", "()Ljava/io/File;", &[])?
                .l()?;
            if dir.is_null() {
                return Ok(None);
            }
            let path_obj = env
                .call_method(&dir, "getAbsolutePath", "()Ljava/lang/String;", &[])?
                .l()?;
            if path_obj.is_null() {
                return Ok(None);
            }
            let jstr = JString::from(path_obj);
            let s = env.get_string(&jstr)?.to_string_lossy().into_owned();
            Ok(Some(PathBuf::from(s)))
        })
        .flatten()
    }

    pub fn open_file_picker() {
        with_env("open_file_picker", |env, activity| {
            env.call_method(activity, "openFilePicker", "()V", &[])?;
            Ok(())
        });
    }

    pub fn poll_incoming_file() -> Option<IncomingFile> {
        with_env("poll_incoming_file", |env, activity| {
            let has_file = env.get_field(activity, "hasPendingFile", "Z")?.z()?;
            if !has_file {
                return Ok(None);
            }

            let name_obj = env
                .call_method(activity, "takePendingName", "()Ljava/lang/String;", &[])?
                .l()?;
            let name = if name_obj.is_null() {
                "Document".to_owned()
            } else {
                let jstr = JString::from(name_obj);
                let s = env.get_string(&jstr)?.to_string_lossy().into_owned();
                s
            };

            let bytes_obj = env
                .call_method(activity, "takePendingBytes", "()[B", &[])?
                .l()?;
            if bytes_obj.is_null() {
                return Ok(None);
            }
            let jarr = JByteArray::from(bytes_obj);
            let bytes = env.convert_byte_array(jarr)?;
            Ok(Some(IncomingFile { name, bytes }))
        })
        .flatten()
    }

    pub fn read_system_prefs() -> SystemPrefs {
        with_env("read_system_prefs", |env, activity| {
            let resources = env
                .call_method(
                    activity,
                    "getResources",
                    "()Landroid/content/res/Resources;",
                    &[],
                )?
                .l()?;
            let config = env
                .call_method(
                    &resources,
                    "getConfiguration",
                    "()Landroid/content/res/Configuration;",
                    &[],
                )?
                .l()?;

            let ui_mode = env.get_field(&config, "uiMode", "I")?.i()?;
            let dark_mode = (ui_mode & 0x30) == 0x20;
            let font_scale = env.get_field(&config, "fontScale", "F")?.f()?;

            let resolver = env
                .call_method(
                    activity,
                    "getContentResolver",
                    "()Landroid/content/ContentResolver;",
                    &[],
                )?
                .l()?;
            let settings = env.find_class("android/provider/Settings$Global")?;
            let key = env.new_string("animator_duration_scale")?;
            let anim_scale = env
                .call_static_method(
                    settings,
                    "getFloat",
                    "(Landroid/content/ContentResolver;Ljava/lang/String;F)F",
                    &[
                        JValue::Object(&resolver),
                        JValue::Object(&key),
                        JValue::Float(1.0),
                    ],
                )?
                .f()?;

            let metrics = env
                .call_method(
                    &resources,
                    "getDisplayMetrics",
                    "()Landroid/util/DisplayMetrics;",
                    &[],
                )?
                .l()?;
            let density = env
                .get_field(&metrics, "density", "F")?
                .f()?
                .clamp(1.0, 5.0);

            let top_inset = system_dimen_dp(env, &resources, "status_bar_height", density)
                .unwrap_or(36.0)
                .clamp(24.0, 64.0);
            let bottom_inset = system_dimen_dp(env, &resources, "navigation_bar_height", density)
                .unwrap_or(24.0)
                .clamp(16.0, 56.0);

            Ok(SystemPrefs {
                dark_mode,
                reduced_motion: anim_scale <= 0.0,
                font_scale,
                top_inset,
                bottom_inset,
            })
        })
        .unwrap_or(SystemPrefs {
            top_inset: 36.0,
            bottom_inset: 24.0,
            ..SystemPrefs::default()
        })
    }

    fn with_env<T>(
        op: &str,
        f: impl FnOnce(&mut jni::JNIEnv<'_>, &JObject<'_>) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let vm_ptr = JAVA_VM.load(Ordering::Acquire);
        let act_ptr = ACTIVITY.load(Ordering::Acquire);
        if vm_ptr.is_null() || act_ptr.is_null() {
            return None;
        }
        // SAFETY: initialized once from AndroidApp in android_main.
        let vm = match unsafe { JavaVM::from_raw(vm_ptr.cast()) } {
            Ok(vm) => vm,
            Err(e) => {
                log::warn!("{op}: JavaVM::from_raw failed: {e}");
                return None;
            }
        };
        let mut env = match vm.attach_current_thread() {
            Ok(env) => env,
            Err(e) => {
                log::warn!("{op}: attach_current_thread failed: {e}");
                return None;
            }
        };
        // SAFETY: act_ptr is Android's global jobject for the NativeActivity.
        let activity = unsafe { JObject::from_raw(act_ptr.cast()) };
        let res = f(&mut env, &activity);
        // Never leave a pending Java exception on the thread; ART CheckJNI aborts on it.
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        match res {
            Ok(v) => Some(v),
            Err(e) => {
                log::warn!("{op} failed: {e}");
                None
            }
        }
    }

    fn system_dimen_dp(
        env: &mut jni::JNIEnv<'_>,
        resources: &JObject<'_>,
        name: &str,
        density: f32,
    ) -> Option<f32> {
        let jname = env.new_string(name).ok()?;
        let jtype = env.new_string("dimen").ok()?;
        let jpkg = env.new_string("android").ok()?;
        let id = env
            .call_method(
                resources,
                "getIdentifier",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
                &[
                    JValue::Object(&jname),
                    JValue::Object(&jtype),
                    JValue::Object(&jpkg),
                ],
            )
            .ok()?
            .i()
            .ok()?;
        if id <= 0 {
            return None;
        }
        let px = env
            .call_method(
                resources,
                "getDimensionPixelSize",
                "(I)I",
                &[JValue::Int(id)],
            )
            .ok()?
            .i()
            .ok()?;
        if px <= 0 {
            return None;
        }
        Some(px as f32 / density)
    }
}

#[cfg(not(target_os = "android"))]
mod imp {
    use std::path::PathBuf;

    use super::{IncomingFile, SystemPrefs};

    pub fn data_dir() -> Option<PathBuf> {
        None
    }

    pub fn open_file_picker() {}

    pub fn poll_incoming_file() -> Option<IncomingFile> {
        None
    }

    pub fn read_system_prefs() -> SystemPrefs {
        SystemPrefs::default()
    }
}

#[cfg(target_os = "android")]
pub use imp::init;
pub use imp::{data_dir, open_file_picker, poll_incoming_file, read_system_prefs};
