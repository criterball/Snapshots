package app.snapshots;

import android.app.NativeActivity;
import android.os.Bundle;

/**
 * The NativeActivity that runs Snapshots' Rust code (libsnapshots.so), plus two lifecycle hooks:
 * leaving the app pauses any playing video; coming back counts a resume, so Rust checks access
 * again and refreshes the library (e.g. after the user granted "All files access").
 */
public class Main extends NativeActivity {
    @Override
    protected void onCreate(Bundle state) {
        Bridge.init(this);
        super.onCreate(state);
    }

    @Override
    protected void onPause() {
        Bridge.pauseAll();
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        Bridge.resumes++;
    }
}
