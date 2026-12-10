//! What only Android can do for the store, asked for through its Java side.
//!
//! The store is a native program inside one Android activity. Handing something to
//! another app (a page to Google Play or the browser) is done the way every Android
//! app does it: an intent to view an address, started from the activity.
//!
//! [Run for real in an Android 14 emulator. Not tried on a phone or an Android TV.]

use crumpet_fetch::{Error, Result};
use jni::objects::{JClass, JObject, JString, JValue};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env};
use slint::android::AndroidApp;
use std::sync::OnceLock;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Keep hold of the activity, once, at start-up.
pub fn remember(app: &AndroidApp) {
    let _ = APP.set(app.clone());
}

/// Do something through Java, with the activity. The virtual machine and the activity
/// are Android's own and outlive the call. Whatever Java throws on the way is caught
/// and comes back as the error (`CaughtJavaException`, with the exception's name).
fn with_java<T>(
    app: &AndroidApp,
    work: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        work(env, &activity)
    })
}

/// Ask Android to show an address: a web page in the browser, an app's page in
/// Google Play. Only https addresses; the caller has checked which.
pub fn view(url: &str) -> Result<()> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::Unsupported(format!("Refusing to open \"{url}\": not an https link")));
    }
    let app = APP.get().ok_or_else(|| Error::Unsupported("Android is not ready to open things yet.".to_string()))?;
    let outcome = with_java(app, |env, activity| {
        let address = env.new_string(url)?;
        let uri = env
            .call_static_method(
                jni_str!("android/net/Uri"),
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&address)],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"),
            &[JValue::Object(&action), JValue::Object(&uri)],
        )?;
        // A new task: the page belongs to the app that shows it, not to the store.
        const NEW_TASK: i32 = 0x1000_0000;
        env.call_method(
            &intent,
            jni_str!("addFlags"),
            jni_sig!("(I)Landroid/content/Intent;"),
            &[JValue::Int(NEW_TASK)],
        )?;
        env.call_method(
            activity,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    });
    match outcome {
        Ok(()) => Ok(()),
        // Nothing on the device can show it (no browser, no store): Java says so by
        // throwing.
        Err(jni::errors::Error::CaughtJavaException { .. }) => {
            Err(Error::Unsupported("Nothing on this device can show that address.".to_string()))
        }
        Err(e) => Err(Error::Unsupported(format!("Android could not open it: {}", in_short(&e)))),
    }
}

/// What went wrong, in a line for the person. What Java threw is given by its own
/// message: the whole error would put a page of stack trace on the screen.
fn in_short(error: &jni::errors::Error) -> String {
    match error {
        jni::errors::Error::CaughtJavaException { name, msg, .. } if msg.is_empty() => name.clone(),
        jni::errors::Error::CaughtJavaException { msg, .. } => msg.clone(),
        other => other.to_string(),
    }
}

/// The Java part that installs an APK (`android/java/…/Installer.java`, built into
/// this file by `scripts/android-dex.sh`), loaded once.
static INSTALLER_DEX: &[u8] = include_bytes!("../android/installer.dex");
static INSTALLER: OnceLock<Global<JClass<'static>>> = OnceLock::new();

/// Install an APK through Android's own installer, which asks the person first, and
/// wait for the answer: `Ok` once it is installed. Where Crumpet Store is not yet allowed to
/// install apps, Android's setting for that is opened, and it says so.
/// [Run in an Android 14 emulator; not tried on a phone or an Android TV.]
pub fn install_apk(apk: &std::path::Path) -> Result<()> {
    let app = APP.get().ok_or_else(|| Error::Unsupported("Android is not ready to install things yet.".to_string()))?;
    let failed = |what: &str| Error::Unsupported(format!("Android could not install it: {what}"));
    // What Android answered, or what went wrong on the way to asking it.
    let asked = with_java(app, |env, activity| -> jni::errors::Result<Result<()>> {
        let class: &JClass = match INSTALLER.get() {
            Some(class) => class,
            None => {
                let loaded = load_installer(env, activity)?;
                INSTALLER.get_or_init(|| loaded)
            }
        };
        let allowed = env
            .call_static_method(
                class,
                jni_str!("allowed"),
                jni_sig!("(Landroid/app/Activity;)Z"),
                &[JValue::Object(activity)],
            )?
            .z()?;
        if !allowed {
            return Ok(Err(Error::Unsupported(
                "Android needs your permission for Crumpet Store to install apps: allow it on the screen that opened, then press Install again."
                    .to_string(),
            )));
        }
        let path = env.new_string(apk.to_string_lossy())?;
        let session = env
            .call_static_method(
                class,
                jni_str!("install"),
                jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)I"),
                &[JValue::Object(activity), JValue::Object(&path)],
            )?
            .i()?;
        // The person is asked by Android; their answer, and then Android's, come later.
        let started = std::time::Instant::now();
        loop {
            let status =
                env.call_static_method(class, jni_str!("status"), jni_sig!("(I)I"), &[JValue::Int(session)])?.i()?;
            match status {
                0 => return Ok(Ok(())),
                // Not answered yet, or the person is being asked.
                -999 | -1 if started.elapsed() < std::time::Duration::from_secs(30 * 60) => {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
                -999 | -1 => {
                    return Ok(Err(Error::Unsupported("Android gave no answer about installing it.".to_string())))
                }
                // Turned down on Android's screen.
                3 => return Ok(Err(Error::Cancelled)),
                other => {
                    let said = env
                        .call_static_method(
                            class,
                            jni_str!("message"),
                            jni_sig!("(I)Ljava/lang/String;"),
                            &[JValue::Int(session)],
                        )
                        .and_then(|value| value.l())
                        .ok()
                        .and_then(|text| JString::cast_local(env, text).ok())
                        .and_then(|text| text.try_to_string(env).ok())
                        .unwrap_or_default();
                    // Trouble asking for the words must not hide what the number says.
                    env.exception_clear();
                    return Ok(Err(Error::Unsupported(match other {
                        5 => "An app of the same name, signed by someone else, is already installed.".to_string(),
                        6 => "There is not enough room on the device to install it.".to_string(),
                        7 => "Android says it is not made for this device.".to_string(),
                        _ if !said.is_empty() => format!("Android could not install it: {said}"),
                        _ => format!("Android could not install it (status {other})."),
                    })));
                }
            }
        }
    });
    asked.map_err(|e| failed(&in_short(&e)))?
}

/// Write the Java part beside the app's own code, read-only (Android refuses one that
/// can be written to), and load it.
fn load_installer(env: &mut Env, activity: &JObject) -> jni::errors::Result<Global<JClass<'static>>> {
    let dir = env.call_method(activity, jni_str!("getCodeCacheDir"), jni_sig!("()Ljava/io/File;"), &[])?.l()?;
    let dir_path = env.call_method(&dir, jni_str!("getAbsolutePath"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
    let dir_path: String = JString::cast_local(env, dir_path)?.try_to_string(env)?;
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
    let parent =
        env.call_method(activity, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
    let loader = env.new_object(
        jni_str!("dalvik/system/DexClassLoader"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V"),
        &[
            JValue::Object(&dex_path),
            JValue::Object(&opt_dir),
            JValue::Object(&JObject::null()),
            JValue::Object(&parent),
        ],
    )?;
    let name = env.new_string("io.github.andrewgbest.bilby.Installer")?;
    let class = env
        .call_method(
            &loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&name)],
        )?
        .l()?;
    let class = JClass::cast_local(env, class)?;
    env.new_global_ref(class)
}

/// Is this package installed? `None` when Android could not be asked. Android shows an
/// app only the packages it may see: an app store may see them all
/// (`QUERY_ALL_PACKAGES`, in the manifest), without which every one is "not found".
pub fn has_package(name: &str) -> Option<bool> {
    let app = APP.get()?;
    let asked = with_java(app, |env, activity| {
        let manager = env
            .call_method(
                activity,
                jni_str!("getPackageManager"),
                jni_sig!("()Landroid/content/pm/PackageManager;"),
                &[],
            )?
            .l()?;
        let package = env.new_string(name)?;
        let found = env.call_method(
            &manager,
            jni_str!("getPackageInfo"),
            jni_sig!("(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;"),
            &[JValue::Object(&package), JValue::Int(0)],
        );
        // Not installed: Android throws "NameNotFoundException", which is the answer. It
        // is looked at and cleared here: left to be caught on the way out, every app
        // that is not there would cost a stack trace put into words.
        let Some(thrown) = env.exception_occurred() else { return found.map(|_| Some(true)) };
        env.exception_clear();
        let missing =
            env.is_instance_of(&thrown, jni_str!("android/content/pm/PackageManager$NameNotFoundException"))?;
        // Any other trouble says nothing either way.
        Ok(missing.then_some(false))
    });
    asked.ok().flatten()
}
