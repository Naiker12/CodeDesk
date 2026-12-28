// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_mangle,
    objects::{JClass, JObject},
};

/// Called after System.loadLibrary, before UniFFI starts any network operation.
#[jni_mangle("com.naikercodes.codedesk.NativeRuntime")]
pub fn initialize<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    context: JObject<'caller>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<ThrowRuntimeExAndDefault>();
}
