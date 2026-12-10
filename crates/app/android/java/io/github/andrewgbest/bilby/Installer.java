// Installing an APK through Android's own installer (a PackageInstaller session), for
// the native app, which cannot receive the broadcast Android answers with.
//
// Built into android/installer.dex by scripts/android-dex.sh, and loaded by
// src/android.rs at run time. [Run in an Android 14 emulator.]
package io.github.andrewgbest.bilby;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

public class Installer extends BroadcastReceiver {
    static final String ACTION = "io.github.andrewgbest.bilby.INSTALL_STATUS";
    /** The name of the word an answer must carry, and the word: made anew at each start. */
    static final String WORD = "io.github.andrewgbest.bilby.WORD";
    static final String SECRET = new java.math.BigInteger(128, new java.security.SecureRandom()).toString(16);
    /** Not answered yet. */
    public static final int WAITING = -999;
    /** Android is asking the person; the answer follows. */
    public static final int ASKING = -1;

    static final Map<Integer, Integer> STATUS = new ConcurrentHashMap<>();
    static final Map<Integer, String> MESSAGE = new ConcurrentHashMap<>();
    static boolean listening;

    /** May this app install others? If not, Android's setting for it is opened. */
    public static boolean allowed(Activity activity) {
        if (Build.VERSION.SDK_INT < 26 || activity.getPackageManager().canRequestPackageInstalls()) {
            return true;
        }
        Intent setting = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.getPackageName()));
        setting.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        activity.startActivity(setting);
        return false;
    }

    /** Write the APK at `path` into a session and commit it. Returns the session. */
    public static int install(Activity activity, String path) throws IOException {
        Context app = activity.getApplicationContext();
        synchronized (Installer.class) {
            if (!listening) {
                IntentFilter filter = new IntentFilter(ACTION);
                if (Build.VERSION.SDK_INT >= 33) {
                    app.registerReceiver(new Installer(), filter, Context.RECEIVER_NOT_EXPORTED);
                } else {
                    app.registerReceiver(new Installer(), filter);
                }
                listening = true;
            }
        }
        PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        File file = new File(path);
        params.setSize(file.length());
        int id = installer.createSession(params);
        PackageInstaller.Session session = installer.openSession(id);
        try {
            InputStream in = new FileInputStream(file);
            OutputStream out = session.openWrite("base.apk", 0, file.length());
            try {
                byte[] buffer = new byte[65536];
                int read;
                while ((read = in.read(buffer)) > 0) {
                    out.write(buffer, 0, read);
                }
                session.fsync(out);
            } finally {
                out.close();
                in.close();
            }
            // Only this app hears the answer, and it carries a word only this run of
            // Crumpet Store knows: before Android 13 any app may send this receiver something,
            // and what it sends must not be taken for Android's answer.
            Intent answer = new Intent(ACTION).setPackage(app.getPackageName()).putExtra(WORD, SECRET);
            int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            PendingIntent pending = PendingIntent.getBroadcast(app, id, answer, flags);
            STATUS.put(id, WAITING);
            session.commit(pending.getIntentSender());
        } catch (IOException | RuntimeException e) {
            session.abandon();
            throw e;
        } finally {
            session.close();
        }
        return id;
    }

    /** PackageInstaller's status for the session (0 installed), ASKING, or WAITING. */
    public static int status(int id) {
        Integer status = STATUS.get(id);
        return status == null ? WAITING : status;
    }

    /** What Android said, when it said anything. */
    public static String message(int id) {
        String message = MESSAGE.get(id);
        return message == null ? "" : message;
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        int id = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1);
        // Not Android answering about an install Crumpet Store began: not acted on.
        if (!SECRET.equals(intent.getStringExtra(WORD)) || !STATUS.containsKey(id)) {
            return;
        }
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            // Android's own screen asking the person: shown now.
            Intent confirm = (Intent) intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm != null) {
                confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                context.startActivity(confirm);
            }
            STATUS.put(id, ASKING);
            return;
        }
        String message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
        if (message != null) {
            MESSAGE.put(id, message);
        }
        STATUS.put(id, status);
    }
}
