package app.snapshots;

import android.app.admin.DeviceAdminReceiver;

/**
 * Only for "turn the screen off" when the photo frame stops (timer or set time). The single
 * policy is force-lock (see res/xml/device_admin.xml): it can lock the screen, nothing else.
 * The user allows it once in photo frame setup and can remove it in Settings.
 */
public class Admin extends DeviceAdminReceiver {
}
