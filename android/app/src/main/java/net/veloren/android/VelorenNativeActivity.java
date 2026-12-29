package net.veloren.android;

import android.app.NativeActivity;
import android.content.Context;
import android.os.Bundle;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * NativeActivity subclass bridging Android soft-keyboard IME commits to Rust.
 */
public class VelorenNativeActivity extends NativeActivity {
    private static final String TAG = "VelorenIme";

    static {
        // Load through ART so JNI symbols resolve and JNI_OnLoad runs (NativeActivity
        // otherwise dlopens via native loader only, hiding native methods from ART).
        try {
            System.loadLibrary("veloren_voxygen");
        } catch (Throwable t) {
            Log.e(TAG, "System.loadLibrary veloren_voxygen failed", t);
        }
    }

    private ImeBridgeView bridgeView;

    private static native void nativeImeCommit(String text);
    private static native void nativeBindBridge(VelorenNativeActivity activity);
    private static native void nativeUnbindBridge();

    private static void forwardCommit(String text) {
        try {
            nativeImeCommit(text);
        } catch (Throwable t) {
            Log.e(TAG, "nativeImeCommit failed", t);
        }
    }

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        bridgeView = new ImeBridgeView(this);
        ViewGroup content = findViewById(android.R.id.content);
        if (content != null) {
            content.addView(bridgeView, 1, 1);
        }
        try {
            nativeBindBridge(this);
        } catch (Throwable t) {
            Log.e(TAG, "nativeBindBridge failed", t);
        }
    }

    @Override
    public void onDestroy() {
        try {
            nativeUnbindBridge();
        } catch (Throwable t) {
            Log.e(TAG, "nativeUnbindBridge failed", t);
        }
        bridgeView = null;
        super.onDestroy();
    }

    public void focusImeBridge() {
        if (bridgeView != null) {
            bridgeView.post(() -> {
                if (bridgeView == null) return;
                try {
                    bridgeView.setVisibility(View.VISIBLE);
                    bridgeView.setFocusable(true);
                    bridgeView.setFocusableInTouchMode(true);
                    bridgeView.requestFocus();
                    InputMethodManager imm =
                            (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                    if (imm != null) {
                        imm.showSoftInput(bridgeView, InputMethodManager.SHOW_FORCED);
                    }
                } catch (Throwable t) {
                    Log.e(TAG, "focusImeBridge failed", t);
                }
            });
        }
    }

    public void blurImeBridge() {
        if (bridgeView != null) {
            bridgeView.post(() -> {
                if (bridgeView == null) return;
                try {
                    InputMethodManager imm =
                            (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                    // Removing focusability forces the view to relinquish IME serving focus.
                    bridgeView.setFocusable(false);
                    bridgeView.clearFocus();
                    if (imm != null) {
                        imm.hideSoftInputFromWindow(bridgeView.getWindowToken(), 0);
                    }
                } catch (Throwable t) {
                    Log.e(TAG, "blurImeBridge failed", t);
                }
            });
        }
    }

    private void dispatchKey(int keyCode) {
        View target = bridgeView != null && bridgeView.getRootView() != null
                ? bridgeView.getRootView() : getWindow().getDecorView();
        target.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, keyCode));
        target.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, keyCode));
    }

    private void dispatchBackspace(int count) {
        int safeCount = Math.min(Math.max(count, 1), 32);
        for (int i = 0; i < safeCount; i++) {
            dispatchKey(KeyEvent.KEYCODE_DEL);
        }
    }

    private static class ImeBridgeView extends View {
        ImeBridgeView(VelorenNativeActivity activity) {
            super(activity);
            setFocusable(true);
            setFocusableInTouchMode(true);
            setAlpha(0f);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo outAttrs) {
            VelorenNativeActivity activity = (VelorenNativeActivity) getContext();
            if (outAttrs != null) {
                outAttrs.inputType = android.text.InputType.TYPE_CLASS_TEXT;
                outAttrs.imeOptions = EditorInfo.IME_ACTION_SEND
                        | EditorInfo.IME_FLAG_NO_FULLSCREEN
                        | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
            }
            return new VelorenInputConnection(activity, this);
        }
    }

    private static class VelorenInputConnection extends BaseInputConnection {
        private final VelorenNativeActivity activity;

        VelorenInputConnection(VelorenNativeActivity activity, View targetView) {
            super(targetView, false);
            this.activity = activity;
        }

        @Override
        public boolean commitText(CharSequence text, int newCursorPosition) {
            if (text != null && text.length() > 0) {
                forwardCommit(text.toString());
            }
            return true;
        }

        @Override
        public boolean setComposingText(CharSequence text, int newCursorPosition) {
            // Swallow pinyin composing strings so only committed Chinese reaches chat.
            return true;
        }

        @Override
        public boolean setComposingRegion(int start, int end) {
            return true;
        }

        @Override
        public boolean finishComposingText() {
            return true;
        }

        @Override
        public boolean performEditorAction(int actionCode) {
            activity.dispatchKey(KeyEvent.KEYCODE_ENTER);
            return true;
        }

        @Override
        public boolean sendKeyEvent(KeyEvent event) {
            View root = activity.getWindow() != null
                    ? activity.getWindow().getDecorView() : null;
            if (root != null) {
                return root.dispatchKeyEvent(event);
            }
            return false;
        }

        @Override
        public boolean deleteSurroundingText(int beforeLength, int afterLength) {
            if (beforeLength > 0) {
                activity.dispatchBackspace(beforeLength);
            }
            return true;
        }
    }
}
