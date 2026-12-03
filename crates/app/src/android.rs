//! What only Android can do for the store, asked for through its Java side.
//!
//! The store is a native program inside one Android activity. Handing something to
//! another app (a page to Google Play or the browser) is done the way every Android
//! app does it: an intent to view an address, started from the activity.
//!
//! [Run for real in an Android 14 emulator. Not tried on a phone or an Android TV.]

use bilby_core::{Error, Result};
use jni::objects::{JObject, JValue};
use slint::android::AndroidApp;
use std::sync::OnceLock;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Keep hold of the activity, once, at start-up.
pub fn remember(app: &AndroidApp) {
    let _ = APP.set(app.clone());
}

/// Ask Android to show an address: a web page in the browser, an app's page in
/// Google Play. Only https addresses; the caller has checked which.
pub fn view(url: &str) -> Result<()> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::Unsupported(format!("Refusing to open \"{url}\": not an https link")));
    }
    let app = APP.get().ok_or_else(|| Error::Unsupported("Android is not ready to open things yet.".to_string()))?;
    let failed = |what: &str| Error::Unsupported(format!("Android could not open it: {what}"));
    // The virtual machine and the activity are Android's own; they outlive this call.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| failed(&e.to_string()))?;
    let mut env = vm.attach_current_thread().map_err(|e| failed(&e.to_string()))?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let outcome = (|| -> jni::errors::Result<()> {
        let address = env.new_string(url)?;
        let uri = env
            .call_static_method(
                "android/net/Uri",
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[JValue::Object(&address)],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[JValue::Object(&action), JValue::Object(&uri)],
        )?;
        // A new task: the page belongs to the app that shows it, not to the store.
        const NEW_TASK: i32 = 0x1000_0000;
        env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(NEW_TASK)])?;
        env.call_method(&activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
        Ok(())
    })();
    // Nothing on the device can show it (no browser, no store): Java says so by
    // throwing, which must be cleared before anything else is asked of it.
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err(Error::Unsupported("Nothing on this device can show that address.".to_string()));
    }
    outcome.map_err(|e| failed(&e.to_string()))
}

/// The Java part that installs an APK (`android/java/…/Installer.java`, built into
/// this file by `scripts/android-dex.sh`), loaded once.
static INSTALLER_DEX: &[u8] = include_bytes!("../android/installer.dex");
static INSTALLER: OnceLock<jni::objects::GlobalRef> = OnceLock::new();

/// Install an APK through Android's own installer, which asks the person first, and
/// wait for the answer: `Ok` once it is installed. Where Bilby is not yet allowed to
/// install apps, Android's setting for that is opened, and it says so.
/// [Run in an Android 14 emulator; not tried on a phone or an Android TV.]
pub fn install_apk(apk: &std::path::Path) -> Result<()> {
    let app = APP.get().ok_or_else(|| Error::Unsupported("Android is not ready to install things yet.".to_string()))?;
    let failed = |what: &str| Error::Unsupported(format!("Android could not install it: {what}"));
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| failed(&e.to_string()))?;
    let mut env = vm.attach_current_thread().map_err(|e| failed(&e.to_string()))?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    // Java says what went wrong by throwing; it has to be cleared before anything else.
    let thrown = |env: &mut jni::AttachGuard, e: jni::errors::Error| {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        failed(&e.to_string())
    };
    let class = match INSTALLER.get() {
        Some(class) => class.clone(),
        None => {
            let loaded = load_installer(&mut env, &activity).map_err(|e| thrown(&mut env, e))?;
            INSTALLER.get_or_init(|| loaded).clone()
        }
    };
    let class = jni::objects::JClass::from(env.new_local_ref(class.as_obj()).map_err(|e| thrown(&mut env, e))?);
    let allowed = env
        .call_static_method(&class, "allowed", "(Landroid/app/Activity;)Z", &[JValue::Object(&activity)])
        .and_then(|value| value.z())
        .map_err(|e| thrown(&mut env, e))?;
    if !allowed {
        return Err(Error::Unsupported(
            "Android needs your permission for Bilby to install apps: allow it on the screen that opened, then press Install again."
                .to_string(),
        ));
    }
    let path = env.new_string(apk.to_string_lossy()).map_err(|e| thrown(&mut env, e))?;
    let session = env
        .call_static_method(
            &class,
            "install",
            "(Landroid/app/Activity;Ljava/lang/String;)I",
            &[JValue::Object(&activity), JValue::Object(&path)],
        )
        .and_then(|value| value.i())
        .map_err(|e| thrown(&mut env, e))?;
    // The person is asked by Android; their answer, and then Android's, come later.
    let started = std::time::Instant::now();
    loop {
        let status = env
            .call_static_method(&class, "status", "(I)I", &[JValue::Int(session)])
            .and_then(|value| value.i())
            .map_err(|e| thrown(&mut env, e))?;
        match status {
            0 => return Ok(()),
            // Not answered yet, or the person is being asked.
            -999 | -1 if started.elapsed() < std::time::Duration::from_secs(30 * 60) => {
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            -999 | -1 => return Err(Error::Unsupported("Android gave no answer about installing it.".to_string())),
            // Turned down on Android's screen.
            3 => return Err(Error::Cancelled),
            other => {
                let said = env
                    .call_static_method(&class, "message", "(I)Ljava/lang/String;", &[JValue::Int(session)])
                    .and_then(|value| value.l())
                    .ok()
                    .and_then(|text| env.get_string(&text.into()).ok().map(String::from))
                    .unwrap_or_default();
                return Err(Error::Unsupported(match other {
                    5 => "An app of the same name, signed by someone else, is already installed.".to_string(),
                    6 => "There is not enough room on the device to install it.".to_string(),
                    7 => "Android says it is not made for this device.".to_string(),
                    _ if !said.is_empty() => format!("Android could not install it: {said}"),
                    _ => format!("Android could not install it (status {other})."),
                }));
            }
        }
    }
}

/// Write the Java part beside the app's own code, read-only (Android refuses one that
/// can be written to), and load it.
fn load_installer(env: &mut jni::AttachGuard, activity: &JObject) -> jni::errors::Result<jni::objects::GlobalRef> {
    let dir = env.call_method(activity, "getCodeCacheDir", "()Ljava/io/File;", &[])?.l()?;
    let dir_path = env.call_method(&dir, "getAbsolutePath", "()Ljava/lang/String;", &[])?.l()?;
    let dir_path: String = env.get_string(&dir_path.into())?.into();
    let dex = std::path::Path::new(&dir_path).join("bilby-installer.dex");
    // Written afresh each start: the file in the app is the one to trust.
    let _ = std::fs::remove_file(&dex);
    if std::fs::write(&dex, INSTALLER_DEX).is_err() {
        return Err(jni::errors::Error::JavaException);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dex, std::fs::Permissions::from_mode(0o444));
    }
    let dex_path = env.new_string(dex.to_string_lossy())?;
    let opt_dir = env.new_string(&dir_path)?;
    let parent = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let loader = env.new_object(
        "dalvik/system/DexClassLoader",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V",
        &[
            JValue::Object(&dex_path),
            JValue::Object(&opt_dir),
            JValue::Object(&JObject::null()),
            JValue::Object(&parent),
        ],
    )?;
    let name = env.new_string("io.github.andrewgbest.bilby.Installer")?;
    let class = env
        .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
        .l()?;
    env.new_global_ref(class)
}

/// Is this package installed? `None` when Android could not be asked. Android shows an
/// app only the packages it may see: an app store may see them all
/// (`QUERY_ALL_PACKAGES`, in the manifest), without which every one is "not found".
pub fn has_package(name: &str) -> Option<bool> {
    let app = APP.get()?;
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let asked = (|| -> jni::errors::Result<()> {
        let manager =
            env.call_method(&activity, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
        let package = env.new_string(name)?;
        env.call_method(
            &manager,
            "getPackageInfo",
            "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            &[JValue::Object(&package), JValue::Int(0)],
        )?;
        Ok(())
    })();
    // Not installed: Android throws "NameNotFoundException", which is the answer. Any
    // other trouble says nothing either way.
    if env.exception_check().unwrap_or(false) {
        let thrown = env.exception_occurred().ok();
        let _ = env.exception_clear();
        let not_found = thrown.is_some_and(|thrown| {
            env.is_instance_of(&thrown, "android/content/pm/PackageManager$NameNotFoundException").unwrap_or(false)
        });
        return not_found.then_some(false);
    }
    asked.ok().map(|_| true)
}
