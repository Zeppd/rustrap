use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use corestrap_downloader::{
    create_zip, download_package, download_packages_batch, extract_package, md5_bytes, md5_file,
    CancelToken, CreateZipRequest, DownloadRequest, ExtractRequest,
};
use serde::Serialize;
use tokio::runtime::Runtime;

pub type ProgressCallback = extern "C" fn(delta_bytes: i64, total_bytes: u64, user_data: *mut c_void);

#[derive(Clone, Copy)]
struct SendUserData(*mut c_void);
unsafe impl Send for SendUserData {}
unsafe impl Sync for SendUserData {}

fn get_runtime() -> Result<&'static Runtime, String> {
    static RT: OnceLock<Result<Runtime, String>> = OnceLock::new();
    match RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(rt) => Ok(rt),
        Err(e) => Err(e.clone()),
    }
}

fn get_http_client() -> Result<Arc<reqwest::Client>, String> {
    static CLIENT: OnceLock<Result<Arc<reqwest::Client>, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .build()
            .map(Arc::new)
            .map_err(|e| e.to_string())
    }) {
        Ok(cli) => Ok(Arc::clone(cli)),
        Err(e) => Err(e.clone()),
    }
}

#[derive(Serialize)]
struct OkResponse<T: Serialize> {
    ok: bool,
    data: T,
}

#[derive(Serialize)]
struct ErrResponse<'a> {
    ok: bool,
    error_code: &'a str,
    error: String,
}

pub(crate) fn json_ok<T: Serialize>(data: T) -> *mut c_char {
    let payload = serde_json::to_string(&OkResponse { ok: true, data })
        .unwrap_or_else(|e| format!("{{\"ok\":false,\"error_code\":\"serialize_error\",\"error\":\"{}\"}}", e));
    into_c_string(payload)
}

pub(crate) fn json_err(code: &str, message: impl Into<String>) -> *mut c_char {
    let payload = serde_json::to_string(&ErrResponse {
        ok: false,
        error_code: code,
        error: message.into(),
    })
    .unwrap_or_else(|_| "{\"ok\":false,\"error_code\":\"serialize_error\",\"error\":\"Failed to serialize error\"}".to_string());
    into_c_string(payload)
}

fn into_c_string(s: String) -> *mut c_char {
    let sanitized = if s.contains('\0') {
        s.replace('\0', "\\u0000")
    } else {
        s
    };
    CString::new(sanitized)
        .unwrap_or_else(|_| CString::new("{\"ok\":false,\"error_code\":\"ffi_error\",\"error\":\"CString failed\"}").unwrap())
        .into_raw()
}

pub(crate) unsafe fn read_c_str(ptr: *const c_char, name: &str) -> Result<String, *mut c_char> {
    if ptr.is_null() {
        return Err(json_err("null_pointer", format!("Parameter '{}' cannot be null", name)));
    }
    CStr::from_ptr(ptr)
        .to_str()
        .map(|s| s.to_string())
        .map_err(|e| json_err("invalid_utf8", format!("Parameter '{}' is not valid UTF-8: {}", name, e)))
}

#[no_mangle]
pub extern "C" fn corestrap_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn corestrap_cancel_token_new() -> *mut CancelToken {
    catch_unwind(|| Box::into_raw(Box::new(CancelToken::new()))).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn corestrap_cancel_token_cancel(ptr: *mut CancelToken) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                (*ptr).cancel();
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn corestrap_cancel_token_free(ptr: *mut CancelToken) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                let _ = Box::from_raw(ptr);
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn corestrap_md5_file(path: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let path_str = match unsafe { read_c_str(path, "path") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        match md5_file(Path::new(&path_str)) {
            Ok(hash) => json_ok(hash),
            Err(e) => json_err("io_error", e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_md5_file"))
}

#[no_mangle]
pub extern "C" fn corestrap_md5_bytes(data: *const u8, len: usize) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if len == 0 {
            return json_ok(md5_bytes(&[]));
        }
        if data.is_null() {
            return json_err("null_pointer", "Parameter 'data' cannot be null when len > 0");
        }
        let slice = unsafe { std::slice::from_raw_parts(data, len) };
        json_ok(md5_bytes(slice))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_md5_bytes"))
}

#[no_mangle]
pub extern "C" fn corestrap_download_package(
    req_json: *const c_char,
    cancel_token: *const CancelToken,
    progress_cb: Option<ProgressCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: DownloadRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        let cancel_opt = if cancel_token.is_null() {
            None
        } else {
            Some(unsafe { (*cancel_token).clone() })
        };
        let ud = SendUserData(user_data);
        let cb_closure = progress_cb.map(|cb| {
            move |delta: i64, total: u64| {
                let raw_ud = ud;
                cb(delta, total, raw_ud.0);
            }
        });

        match rt.block_on(download_package(&client, &req, cancel_opt.as_ref(), cb_closure)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_download_package"))
}

#[no_mangle]
pub extern "C" fn corestrap_download_packages_batch(
    req_json: *const c_char,
    max_concurrency: u32,
    cancel_token: *const CancelToken,
    progress_cb: Option<ProgressCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let requests: Vec<DownloadRequest> = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        let cancel_opt = if cancel_token.is_null() {
            None
        } else {
            Some(unsafe { (*cancel_token).clone() })
        };
        let ud = SendUserData(user_data);
        let cb_closure = progress_cb.map(|cb| {
            move |delta: i64, total: u64| {
                let raw_ud = ud;
                cb(delta, total, raw_ud.0);
            }
        });

        match rt.block_on(download_packages_batch(
            client,
            requests,
            max_concurrency as usize,
            cancel_opt,
            cb_closure,
        )) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_download_packages_batch"))
}

#[no_mangle]
pub extern "C" fn corestrap_extract_package(
    req_json: *const c_char,
    cancel_token: *const CancelToken,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: ExtractRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let cancel_opt = if cancel_token.is_null() {
            None
        } else {
            Some(unsafe { &*cancel_token })
        };

        match extract_package(&req, cancel_opt) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_extract_package"))
}

#[no_mangle]
pub extern "C" fn corestrap_create_zip(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: CreateZipRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };

        match create_zip(&req) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_create_zip"))
}

// --- Component 2: FastFlags & Config Manager FFI ---

use std::collections::BTreeMap;
use corestrap_fastflags::{parse_import_json, validate_flag, FastFlagStore};

#[no_mangle]
pub extern "C" fn corestrap_ff_new() -> *mut FastFlagStore {
    catch_unwind(|| Box::into_raw(Box::new(FastFlagStore::new()))).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn corestrap_ff_free(ptr: *mut FastFlagStore) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                let _ = Box::from_raw(ptr);
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn corestrap_ff_load(
    ptr: *mut FastFlagStore,
    path: *const c_char,
    create_backup: bool,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let path_str = match unsafe { read_c_str(path, "path") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let store = unsafe { &mut *ptr };
        match store.load(Path::new(&path_str), create_backup) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_load"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_save(ptr: *mut FastFlagStore, path: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let path_str = match unsafe { read_c_str(path, "path") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let store = unsafe { &mut *ptr };
        match store.save(Path::new(&path_str)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_save"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_set(
    ptr: *mut FastFlagStore,
    key: *const c_char,
    value_or_null: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let key_str = match unsafe { read_c_str(key, "key") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let val_opt = if value_or_null.is_null() {
            None
        } else {
            match unsafe { read_c_str(value_or_null, "value") } {
                Ok(s) => Some(s),
                Err(e) => return e,
            }
        };
        let store = unsafe { &mut *ptr };
        store.set_value(&key_str, val_opt);
        json_ok(true)
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_set"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_get(ptr: *const FastFlagStore, key: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let key_str = match unsafe { read_c_str(key, "key") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let store = unsafe { &*ptr };
        json_ok(store.get_value(&key_str).map(|s| s.to_string()))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_get"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_set_preset(
    ptr: *mut FastFlagStore,
    prefix: *const c_char,
    value_or_null: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let prefix_str = match unsafe { read_c_str(prefix, "prefix") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let val_opt = if value_or_null.is_null() {
            None
        } else {
            match unsafe { read_c_str(value_or_null, "value") } {
                Ok(s) => Some(s),
                Err(e) => return e,
            }
        };
        let store = unsafe { &mut *ptr };
        store.set_preset(&prefix_str, val_opt);
        json_ok(true)
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_set_preset"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_set_preset_enum(
    ptr: *mut FastFlagStore,
    prefix: *const c_char,
    target: *const c_char,
    value_or_null: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let prefix_str = match unsafe { read_c_str(prefix, "prefix") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let target_str = match unsafe { read_c_str(target, "target") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let val_opt = if value_or_null.is_null() {
            None
        } else {
            match unsafe { read_c_str(value_or_null, "value") } {
                Ok(s) => Some(s),
                Err(e) => return e,
            }
        };
        let store = unsafe { &mut *ptr };
        store.set_preset_enum(&prefix_str, &target_str, val_opt);
        json_ok(true)
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_set_preset_enum"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_get_preset(
    ptr: *const FastFlagStore,
    name: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let name_str = match unsafe { read_c_str(name, "name") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let store = unsafe { &*ptr };
        json_ok(store.get_preset(&name_str).map(|s| s.to_string()))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_get_preset"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_is_changed(ptr: *const FastFlagStore) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return 0;
        }
        let store = unsafe { &*ptr };
        if store.is_changed() { 1 } else { 0 }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn corestrap_ff_get_all(ptr: *const FastFlagStore) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let store = unsafe { &*ptr };
        json_ok(store.get_all())
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_get_all"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_replace_all(
    ptr: *mut FastFlagStore,
    json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return json_err("null_pointer", "FastFlagStore pointer is null");
        }
        let raw = match unsafe { read_c_str(json, "json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let map: BTreeMap<String, String> = match serde_json::from_str(&raw) {
            Ok(m) => m,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let store = unsafe { &mut *ptr };
        store.replace_all(map);
        json_ok(true)
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_replace_all"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_validate(name: *const c_char, value: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let name_str = match unsafe { read_c_str(name, "name") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let val_str = match unsafe { read_c_str(value, "value") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        json_ok(validate_flag(&name_str, &val_str))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_validate"))
}

#[no_mangle]
pub extern "C" fn corestrap_ff_parse_import_json(raw_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(raw_json, "raw_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        match parse_import_json(&raw) {
            Ok(map) => json_ok(map),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_ff_parse_import_json"))
}

// --- Component 3: Activity Watcher FFI ---

use corestrap_activity::ActivityWatcherHandle;

pub type ActivityEventCallback = extern "C" fn(event_json: *const c_char, user_data: *mut c_void);

#[no_mangle]
pub extern "C" fn corestrap_activity_create(
    log_file_or_null: *const c_char,
    log_dir_or_null: *const c_char,
) -> *mut ActivityWatcherHandle {
    catch_unwind(AssertUnwindSafe(|| {
        let log_file = if log_file_or_null.is_null() {
            None
        } else {
            unsafe { CStr::from_ptr(log_file_or_null).to_str().ok().map(|s| s.to_string()) }
        };
        let log_dir = if log_dir_or_null.is_null() {
            None
        } else {
            unsafe { CStr::from_ptr(log_dir_or_null).to_str().ok().map(|s| s.to_string()) }
        };
        Box::into_raw(Box::new(ActivityWatcherHandle::new(log_file, log_dir)))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn corestrap_activity_start(
    handle: *mut ActivityWatcherHandle,
    event_cb: Option<ActivityEventCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "ActivityWatcherHandle pointer is null");
        }
        let Some(cb) = event_cb else {
            return json_err("null_pointer", "event_cb cannot be null");
        };
        let ud = SendUserData(user_data);
        let watcher = unsafe { &mut *handle };
        match watcher.start(move |ev| {
            if let Ok(json) = serde_json::to_string(&ev) {
                let sanitized = if json.contains('\0') {
                    json.replace('\0', "\\u0000")
                } else {
                    json
                };
                if let Ok(cstr) = CString::new(sanitized) {
                    let raw_ud = ud;
                    cb(cstr.as_ptr(), raw_ud.0);
                }
            }
        }) {
            Ok(()) => json_ok(true),
            Err(e) => json_err("start_error", e),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_activity_start"))
}

#[no_mangle]
pub extern "C" fn corestrap_activity_feed_line(
    handle: *mut ActivityWatcherHandle,
    line: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "ActivityWatcherHandle pointer is null");
        }
        let line_str = match unsafe { read_c_str(line, "line") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let watcher = unsafe { &*handle };
        json_ok(watcher.feed_line(&line_str))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_activity_feed_line"))
}

#[no_mangle]
pub extern "C" fn corestrap_activity_get_state(
    handle: *const ActivityWatcherHandle,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "ActivityWatcherHandle pointer is null");
        }
        let watcher = unsafe { &*handle };
        json_ok(watcher.get_state())
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_activity_get_state"))
}

#[no_mangle]
pub extern "C" fn corestrap_activity_stop(handle: *mut ActivityWatcherHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            unsafe {
                (*handle).stop();
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn corestrap_activity_destroy(handle: *mut ActivityWatcherHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            unsafe {
                let _ = Box::from_raw(handle);
            }
        }
    }));
}

// --- Component 4: Discord Rich Presence FFI ---

use std::sync::Mutex;
use corestrap_rpc::{
    ApplyThumbnailsInput, GamePresenceInput, PresenceManager, RpcContextInput, RpcMessageInput,
};

pub struct RpcHandle(Mutex<PresenceManager>);

#[no_mangle]
pub extern "C" fn corestrap_rpc_create(
    client_id: *const c_char,
    custom_endpoint_or_null: *const c_char,
) -> *mut RpcHandle {
    catch_unwind(AssertUnwindSafe(|| {
        if client_id.is_null() {
            return std::ptr::null_mut();
        }
        let Ok(id_str) = (unsafe { CStr::from_ptr(client_id).to_str() }) else {
            return std::ptr::null_mut();
        };
        let endpoint = if custom_endpoint_or_null.is_null() {
            None
        } else {
            unsafe {
                CStr::from_ptr(custom_endpoint_or_null)
                    .to_str()
                    .ok()
                    .map(|s| s.to_string())
            }
        };
        Box::into_raw(Box::new(RpcHandle(Mutex::new(PresenceManager::new(
            id_str, endpoint,
        )))))
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_connect(handle: *mut RpcHandle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let mgr = unsafe { &*handle };
        let Ok(mut guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        match guard.connect() {
            Ok(()) => json_ok(true),
            Err(e) => json_err("ipc_error", e),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_connect"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_set_game(
    handle: *mut RpcHandle,
    game_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let raw = match unsafe { read_c_str(game_json, "game_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let input: GamePresenceInput = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let mgr = unsafe { &*handle };
        let Ok(mut guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        json_ok(guard.set_game(&input))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_set_game"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_clear_game(handle: *mut RpcHandle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let mgr = unsafe { &*handle };
        let Ok(mut guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        json_ok(guard.clear_game())
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_clear_game"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_process_message(
    handle: *mut RpcHandle,
    msg_json: *const c_char,
    ctx_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let raw_msg = match unsafe { read_c_str(msg_json, "msg_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let raw_ctx = match unsafe { read_c_str(ctx_json, "ctx_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let msg: RpcMessageInput = match serde_json::from_str(&raw_msg) {
            Ok(v) => v,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let ctx: RpcContextInput = match serde_json::from_str(&raw_ctx) {
            Ok(v) => v,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let mgr = unsafe { &*handle };
        let Ok(mut guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        json_ok(guard.process_rpc_message(&msg, &ctx))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_process_message"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_apply_thumbnails(
    handle: *mut RpcHandle,
    thumbs_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let raw = match unsafe { read_c_str(thumbs_json, "thumbs_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let input: ApplyThumbnailsInput = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let mgr = unsafe { &*handle };
        let Ok(mut guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        json_ok(guard.apply_thumbnails(&input))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_apply_thumbnails"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_set_visibility(
    handle: *mut RpcHandle,
    visible: bool,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let mgr = unsafe { &*handle };
        let Ok(mut guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        json_ok(guard.set_visibility(visible))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_set_visibility"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_get_state(handle: *const RpcHandle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return json_err("null_pointer", "RpcHandle pointer is null");
        }
        let mgr = unsafe { &*handle };
        let Ok(guard) = mgr.0.lock() else {
            return json_err("lock_error", "RpcHandle mutex poisoned");
        };
        json_ok(guard.get_state())
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_rpc_get_state"))
}

#[no_mangle]
pub extern "C" fn corestrap_rpc_destroy(handle: *mut RpcHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            unsafe {
                let _ = Box::from_raw(handle);
            }
        }
    }));
}

// ============================================================================
// Auto-Updater & SHA-256 FFI (corestrap-updater)
// ============================================================================

pub type UpdateProgressCallback =
    extern "C" fn(downloaded_bytes: u64, total_bytes: u64, user_data: *mut c_void);

#[no_mangle]
pub extern "C" fn corestrap_updater_compare_versions(
    v1: *const c_char,
    v2: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let s1 = match unsafe { read_c_str(v1, "v1") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let s2 = match unsafe { read_c_str(v2, "v2") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        match corestrap_updater::compare_versions(&s1, &s2) {
            Ok(cmp) => json_ok(cmp),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_updater_compare_versions"))
}

#[no_mangle]
pub extern "C" fn corestrap_updater_parse_sha256(
    checksums: *const c_char,
    asset_name: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw_sums = match unsafe { read_c_str(checksums, "checksums") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let raw_name = match unsafe { read_c_str(asset_name, "asset_name") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        json_ok(corestrap_updater::parse_expected_sha256(&raw_sums, &raw_name))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_updater_parse_sha256"))
}

#[no_mangle]
pub extern "C" fn corestrap_updater_check(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_updater::CheckUpdateRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };

        match rt.block_on(corestrap_updater::check_for_update(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_updater_check"))
}

#[no_mangle]
pub extern "C" fn corestrap_updater_download(
    req_json: *const c_char,
    cancel_token: *const CancelToken,
    progress_cb: Option<UpdateProgressCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_updater::DownloadUpdateRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        let cancel_opt = if cancel_token.is_null() {
            None
        } else {
            Some(unsafe { (*cancel_token).clone() })
        };
        let ud = SendUserData(user_data);
        let cb_closure = progress_cb.map(|cb| {
            move |downloaded: u64, total: u64| {
                let raw_ud = ud;
                cb(downloaded, total, raw_ud.0);
            }
        });

        match rt.block_on(corestrap_updater::download_update(
            &client,
            &req,
            cancel_opt.as_ref(),
            cb_closure,
        )) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_updater_download"))
}

// ============================================================================
// Roblox Deployment, ApplicationSettings & Manifest FFI (corestrap-deployment)
// ============================================================================

#[no_mangle]
pub extern "C" fn corestrap_deployment_probe_mirrors(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_deployment::ProbeMirrorsRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_deployment::probe_optimal_mirror(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_probe_mirrors"))
}

#[no_mangle]
pub extern "C" fn corestrap_deployment_get_client_version(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_deployment::ClientVersionRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_deployment::fetch_client_version(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_get_client_version"))
}

#[no_mangle]
pub extern "C" fn corestrap_deployment_get_app_settings(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_deployment::ApplicationSettingsRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_deployment::fetch_application_settings(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_get_app_settings"))
}

#[no_mangle]
pub extern "C" fn corestrap_deployment_parse_package_manifest(data: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(data, "data") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        match corestrap_deployment::parse_package_manifest(&raw) {
            Ok(pkgs) => json_ok(pkgs),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_parse_package_manifest"))
}

#[no_mangle]
pub extern "C" fn corestrap_deployment_fetch_package_manifest(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_deployment::FetchManifestRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_deployment::fetch_package_manifest(&client, &req)) {
            Ok(pkgs) => json_ok(pkgs),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_fetch_package_manifest"))
}

#[no_mangle]
pub extern "C" fn corestrap_deployment_parse_file_manifest(data: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(data, "data") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        json_ok(corestrap_deployment::parse_file_manifest(&raw))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_parse_file_manifest"))
}

#[no_mangle]
pub extern "C" fn corestrap_deployment_fetch_file_manifest(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_deployment::FetchManifestRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_deployment::fetch_file_manifest(&client, &req)) {
            Ok(entries) => json_ok(entries),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_deployment_fetch_file_manifest"))
}

// ============================================================================
// Cache Cleaner, Config Backup/Restore & Mods Sync FFI (corestrap-files)
// ============================================================================

#[no_mangle]
pub extern "C" fn corestrap_files_scan_cache(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_files::ScanCacheRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        json_ok(corestrap_files::scan_cache(&req))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_files_scan_cache"))
}

#[no_mangle]
pub extern "C" fn corestrap_files_clean_cache(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_files::CleanCacheRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        json_ok(corestrap_files::clean_cache(&req))
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_files_clean_cache"))
}

#[no_mangle]
pub extern "C" fn corestrap_files_backup_config(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_files::BackupConfigRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        match corestrap_files::backup_config(&req) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_files_backup_config"))
}

#[no_mangle]
pub extern "C" fn corestrap_files_inspect_backup(zip_path: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let path_str = match unsafe { read_c_str(zip_path, "zip_path") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        match corestrap_files::inspect_backup(Path::new(&path_str)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_files_inspect_backup"))
}

#[no_mangle]
pub extern "C" fn corestrap_files_restore_backup(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_files::RestoreConfigRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        match corestrap_files::restore_backup(&req) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_files_restore_backup"))
}

#[no_mangle]
pub extern "C" fn corestrap_files_sync_mods(
    req_json: *const c_char,
    cancel_token: *const CancelToken,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_files::SyncModsRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let cancel_opt = if cancel_token.is_null() {
            None
        } else {
            Some(unsafe { (*cancel_token).clone() })
        };
        match corestrap_files::sync_mods(&req, cancel_opt.as_ref()) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_files_sync_mods"))
}

// ============================================================================
// Roblox Game, Thumbnail, User & Server Location API FFI (corestrap-roblox-api)
// ============================================================================

#[no_mangle]
pub extern "C" fn corestrap_roblox_fetch_thumbnails(
    req_json: *const c_char,
    cancel_token: *const CancelToken,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_roblox_api::ThumbnailBatchRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        let cancel_opt = if cancel_token.is_null() {
            None
        } else {
            Some(unsafe { (*cancel_token).clone() })
        };
        match rt.block_on(corestrap_roblox_api::fetch_thumbnails_batch(
            &client,
            &req,
            cancel_opt.as_ref(),
        )) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| json_err("panic", "Unexpected panic in corestrap_roblox_fetch_thumbnails"))
}

#[no_mangle]
pub extern "C" fn corestrap_roblox_fetch_universe_details(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_roblox_api::UniverseDetailsRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_roblox_api::fetch_universe_details(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| {
        json_err(
            "panic",
            "Unexpected panic in corestrap_roblox_fetch_universe_details",
        )
    })
}

#[no_mangle]
pub extern "C" fn corestrap_roblox_fetch_user_details(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_roblox_api::UserDetailsRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_roblox_api::fetch_user_details(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| {
        json_err(
            "panic",
            "Unexpected panic in corestrap_roblox_fetch_user_details",
        )
    })
}

#[no_mangle]
pub extern "C" fn corestrap_roblox_query_server_location(req_json: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let raw = match unsafe { read_c_str(req_json, "req_json") } {
            Ok(s) => s,
            Err(e) => return e,
        };
        let req: corestrap_roblox_api::ServerLocationRequest = match serde_json::from_str(&raw) {
            Ok(r) => r,
            Err(e) => return json_err("invalid_json", e.to_string()),
        };
        let rt = match get_runtime() {
            Ok(r) => r,
            Err(e) => return json_err("runtime_error", e),
        };
        let client = match get_http_client() {
            Ok(c) => c,
            Err(e) => return json_err("http_init_error", e),
        };
        match rt.block_on(corestrap_roblox_api::query_server_location(&client, &req)) {
            Ok(res) => json_ok(res),
            Err(e) => json_err(e.code(), e.to_string()),
        }
    }))
    .unwrap_or_else(|_| {
        json_err(
            "panic",
            "Unexpected panic in corestrap_roblox_query_server_location",
        )
    })
}
