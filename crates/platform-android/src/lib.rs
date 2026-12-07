//! Android JNI bridge to `io.github.openoffice.MainActivity`:
//! - Launches Android's system file picker (`ACTION_OPEN_DOCUMENT`)
//! - Polls incoming files from `ACTION_VIEW`, `ACTION_SEND`, or the file picker
//! - Reads system dark mode, reduced motion, font scale, and safe-area insets
//!
//! Compiles as a harmless stub on desktop targets.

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
    use jni::objects::{JByteArray, JObject, JString, JValue};
    use jni::JavaVM;

    use super::{IncomingFile, SystemPrefs};

    pub fn open_file_picker() {
        if let Err(e) = open_file_picker_inner() {
            log::warn!("failed to launch Android file picker: {e}");
        }
    }

    pub fn poll_incoming_file() -> Option<IncomingFile> {
        match poll_incoming_file_inner() {
            Ok(file) => file,
            Err(e) => {
                log::warn!("failed to poll incoming file: {e}");
                None
            }
        }
    }

    pub fn read_system_prefs() -> SystemPrefs {
        match read_system_prefs_inner() {
            Ok(prefs) => prefs,
            Err(e) => {
                log::warn!("failed to read Android system preferences: {e}");
                SystemPrefs::default()
            }
        }
    }

    fn attach() -> jni::errors::Result<(JavaVM, JObject<'static>)> {
        let ctx = ndk_context::android_context();
        // SAFETY: ndk_context is initialized by android-activity before android_main runs.
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }?;
        let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
        Ok((vm, activity))
    }

    fn open_file_picker_inner() -> jni::errors::Result<()> {
        let (vm, activity) = attach()?;
        let mut env = vm.attach_current_thread()?;
        env.call_method(&activity, "openFilePicker", "()V", &[])?;
        Ok(())
    }

    fn poll_incoming_file_inner() -> jni::errors::Result<Option<IncomingFile>> {
        let (vm, activity) = attach()?;
        let mut env = vm.attach_current_thread()?;

        let has_file = env.get_field(&activity, "hasPendingFile", "Z")?.z()?;
        if !has_file {
            return Ok(None);
        }

        let name_obj = env
            .call_method(&activity, "takePendingName", "()Ljava/lang/String;", &[])?
            .l()?;
        let name = if name_obj.is_null() {
            "Document".to_owned()
        } else {
            let jstr = JString::from(name_obj);
            let s = env.get_string(&jstr)?.to_string_lossy().into_owned();
            s
        };

        let bytes_obj = env
            .call_method(&activity, "takePendingBytes", "()[B", &[])?
            .l()?;
        if bytes_obj.is_null() {
            return Ok(None);
        }
        let jarr = JByteArray::from(bytes_obj);
        let bytes = env.convert_byte_array(jarr)?;
        Ok(Some(IncomingFile { name, bytes }))
    }

    fn read_system_prefs_inner() -> jni::errors::Result<SystemPrefs> {
        let (vm, activity) = attach()?;
        let mut env = vm.attach_current_thread()?;

        let resources = env
            .call_method(
                &activity,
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
                &activity,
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

        let top_inset = system_dimen_dp(&mut env, &resources, "status_bar_height", density)
            .unwrap_or(36.0)
            .clamp(24.0, 64.0);
        let bottom_inset = system_dimen_dp(&mut env, &resources, "navigation_bar_height", density)
            .unwrap_or(24.0)
            .clamp(16.0, 56.0);

        Ok(SystemPrefs {
            dark_mode,
            reduced_motion: anim_scale <= 0.0,
            font_scale,
            top_inset,
            bottom_inset,
        })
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
    use super::{IncomingFile, SystemPrefs};

    pub fn open_file_picker() {}

    pub fn poll_incoming_file() -> Option<IncomingFile> {
        None
    }

    pub fn read_system_prefs() -> SystemPrefs {
        SystemPrefs::default()
    }
}

pub use imp::{open_file_picker, poll_incoming_file, read_system_prefs};
