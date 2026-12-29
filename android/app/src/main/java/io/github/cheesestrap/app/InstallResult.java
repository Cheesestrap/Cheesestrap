package io.github.cheesestrap.app;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Android tells here how an install went. Closed to every other app. */
public class InstallResult extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        Installer installer = Installer.current;
        if (installer != null) installer.result(intent);
    }
}
