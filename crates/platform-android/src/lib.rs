//! Android JNI bridge: reads the incoming `ACTION_VIEW` intent via
//! `ContentResolver` and queries system dark-mode, font-scale, and reduced-motion
//! preferences. Compiles as a harmless stub on desktop targets.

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
    use jni::objects::{JObject, JString, JValue};
    use jni::JavaVM;

    use super::{IncomingFile, SystemPrefs};

    const CHUNK_SIZE: usize = 64 * 1024;

    pub fn read_launch_intent(max_bytes: u64) -> Option<IncomingFile> {
        match read_launch_intent_inner(max_bytes) {
            Ok(file) => file,
            Err(e) => {
                log::warn!("failed to read launch intent: {e}");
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

    fn read_launch_intent_inner(max_bytes: u64) -> jni::errors::Result<Option<IncomingFile>> {
        let (vm, activity) = attach()?;
        let mut env = vm.attach_current_thread()?;

        let intent = env
            .call_method(&activity, "getIntent", "()Landroid/content/Intent;", &[])?
            .l()?;
        if intent.is_null() {
            return Ok(None);
        }

        let uri = env
            .call_method(&intent, "getData", "()Landroid/net/Uri;", &[])?
            .l()?;
        if uri.is_null() {
            return Ok(None);
        }

        let name = uri_display_name(&mut env, &uri).unwrap_or_else(|| "Document".to_owned());

        let resolver = env
            .call_method(
                &activity,
                "getContentResolver",
                "()Landroid/content/ContentResolver;",
                &[],
            )?
            .l()?;
        if resolver.is_null() {
            return Ok(None);
        }

        let stream = env
            .call_method(
                &resolver,
                "openInputStream",
                "(Landroid/net/Uri;)Ljava/io/InputStream;",
                &[JValue::Object(&uri)],
            )?
            .l()?;
        if stream.is_null() {
            return Ok(None);
        }

        let jbuf = env.new_byte_array(CHUNK_SIZE as i32)?;
        let mut tmp = vec![0i8; CHUNK_SIZE];
        let mut out = Vec::new();
        let cap = max_bytes.saturating_add(1);

        loop {
            let n = env
                .call_method(&stream, "read", "([B)I", &[JValue::Object(&jbuf)])?
                .i()?;
            if n <= 0 {
                break;
            }
            let count = (n as usize).min(CHUNK_SIZE);
            if let Some(slice) = tmp.get_mut(..count) {
                env.get_byte_array_region(&jbuf, 0, slice)?;
                out.extend(slice.iter().map(|&b| b as u8));
            }
            if out.len() as u64 >= cap {
                break;
            }
        }

        let _ = env.call_method(&stream, "close", "()V", &[]);
        Ok(Some(IncomingFile { name, bytes: out }))
    }

    fn uri_display_name(env: &mut jni::JNIEnv<'_>, uri: &JObject<'_>) -> Option<String> {
        let seg = env
            .call_method(uri, "getLastPathSegment", "()Ljava/lang/String;", &[])
            .ok()?
            .l()
            .ok()?;
        if seg.is_null() {
            return None;
        }
        let jstr = JString::from(seg);
        let raw = env.get_string(&jstr).ok()?.to_string_lossy().into_owned();
        let leaf = raw.rsplit('/').next().unwrap_or(&raw).trim();
        if leaf.is_empty() {
            None
        } else {
            Some(leaf.to_owned())
        }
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

    pub fn read_launch_intent(_max_bytes: u64) -> Option<IncomingFile> {
        None
    }

    pub fn read_system_prefs() -> SystemPrefs {
        SystemPrefs::default()
    }
}

pub use imp::{read_launch_intent, read_system_prefs};
