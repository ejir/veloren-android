#![allow(unsafe_code)]
//! Android IME bridge: receives text committed by our custom InputConnection
//! (via VelorenNativeActivity) and applies focus to the IME bridge View.

use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{Mutex, OnceLock},
};

use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString},
    sys::{JNI_VERSION_1_6, JavaVM as RawJavaVM, jint},
};

static COMMITS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static JAVA_VM: OnceLock<usize> = OnceLock::new();
static ACTIVITY_REF: Mutex<Option<GlobalRef>> = Mutex::new(None);

pub fn drain_commits() -> Vec<String> {
    COMMITS
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default()
}

/// Moves Android view focus onto (or away from) our IME bridge view so that the
/// soft keyboard binds to `VelorenInputConnection` and shows or hides.
pub fn set_ime_focus(focus: bool) {
    let Some(&raw_vm) = JAVA_VM.get() else {
        return;
    };
    let Ok(vm) = (unsafe { JavaVM::from_raw(raw_vm as *mut RawJavaVM) }) else {
        return;
    };
    let Ok(mut guard) = vm.attach_current_thread() else {
        return;
    };
    let env: &mut JNIEnv<'_> = &mut *guard;
    let result = (|| {
        let Ok(slot) = ACTIVITY_REF.lock() else {
            return Ok(());
        };
        let Some(activity) = slot.as_ref() else {
            return Ok(());
        };
        let method = if focus {
            "focusImeBridge"
        } else {
            "blurImeBridge"
        };
        env.call_method(activity.as_obj(), method, "()V", &[])?;
        Ok::<(), jni::errors::Error>(())
    })();
    if let Err(e) = result {
        eprintln!("[ime-bridge] set_ime_focus({focus}) failed: {e:?}");
        let _ = env.exception_clear();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut RawJavaVM, _reserved: *mut c_void) -> jint {
    if !vm.is_null() {
        let _ = JAVA_VM.set(vm as usize);
    }
    JNI_VERSION_1_6
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_net_veloren_android_VelorenNativeActivity_nativeBindBridge(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    activity: JObject<'_>,
) {
    if let Ok(global) = env.new_global_ref(&activity)
        && let Ok(mut slot) = ACTIVITY_REF.lock()
    {
        *slot = Some(global);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_net_veloren_android_VelorenNativeActivity_nativeUnbindBridge(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) {
    if let Ok(mut slot) = ACTIVITY_REF.lock() {
        *slot = None;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_net_veloren_android_VelorenNativeActivity_nativeImeCommit(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    text: JString<'_>,
) {
    let committed: Result<String, _> = env.get_string(&text).map(String::from);
    if let Ok(s) = committed
        && !s.is_empty()
        && let Ok(mut q) = COMMITS.lock()
    {
        q.push_back(s);
    }
}
