use jni::objects::{JClass, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;

use crate::api;

fn get_str(env: &mut JNIEnv, s: JString) -> String {
    env.get_string(&s)
        .map(|js| js.into())
        .unwrap_or_default()
}

fn to_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_version(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    to_jstring(&mut env, &api::version())
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_defaultStateJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    to_jstring(&mut env, &api::default_state_json())
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_viewStateJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    to_jstring(&mut env, &api::view_state_json(&st))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_importTextJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    group_id: JString,
    raw_text: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let gid = get_str(&mut env, group_id);
    let raw = get_str(&mut env, raw_text);
    to_jstring(&mut env, &api::import_text_json(&st, &gid, &raw))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_applySubscriptionJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    group_id: JString,
    body: JString,
    userinfo_header: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let gid = get_str(&mut env, group_id);
    let b = get_str(&mut env, body);
    let u = get_str(&mut env, userinfo_header);
    to_jstring(&mut env, &api::apply_subscription_json(&st, &gid, &b, &u))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_upsertGroupJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    form_json: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let form = get_str(&mut env, form_json);
    to_jstring(&mut env, &api::upsert_group_json(&st, &form))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_deleteGroupJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    group_id: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let gid = get_str(&mut env, group_id);
    to_jstring(&mut env, &api::delete_group_json(&st, &gid))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_upsertNodeJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    form_json: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let form = get_str(&mut env, form_json);
    to_jstring(&mut env, &api::upsert_node_json(&st, &form))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_upsertChainJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    form_json: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let form = get_str(&mut env, form_json);
    to_jstring(&mut env, &api::upsert_chain_json(&st, &form))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_deleteProfileJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    profile_id: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let pid = get_str(&mut env, profile_id);
    to_jstring(&mut env, &api::delete_profile_json(&st, &pid))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_updateSettingsJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    patch_json: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let patch = get_str(&mut env, patch_json);
    to_jstring(&mut env, &api::update_settings_json(&st, &patch))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_updateLatenciesJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    map_json: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let map = get_str(&mut env, map_json);
    to_jstring(&mut env, &api::update_latencies_json(&st, &map))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_compileAndroidPlanJson(
    mut env: JNIEnv,
    _class: JClass,
    state_json: JString,
    profile_id: JString,
    base_port: jint,
    asset_dir: JString,
    protect_path: JString,
) -> jstring {
    let st = get_str(&mut env, state_json);
    let pid = get_str(&mut env, profile_id);
    let ad = get_str(&mut env, asset_dir);
    let pp = get_str(&mut env, protect_path);
    let bp = base_port.clamp(1024, 65000) as u16;
    to_jstring(&mut env, &api::compile_android_plan_json(&st, &pid, bp, &ad, &pp))
}

#[no_mangle]
pub extern "system" fn Java_com_imobox_android_bridge_NativeBridge_stripAnsi(
    mut env: JNIEnv,
    _class: JClass,
    raw: JString,
) -> jstring {
    let s = get_str(&mut env, raw);
    to_jstring(&mut env, &api::strip_ansi(&s))
}
