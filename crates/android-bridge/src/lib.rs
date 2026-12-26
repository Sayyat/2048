use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::jstring,
};
use snake2048_core::mobile::MobileSession;
use std::sync::{Mutex, OnceLock};
static SESSION: OnceLock<Mutex<MobileSession>> = OnceLock::new();
#[unsafe(no_mangle)]
pub extern "system" fn Java_kz_snake2048_assistant_NativeSolver_session(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> Result<String, String> {
            let input: String = env.get_string(&input).map_err(|e| e.to_string())?.into();
            let mut session = SESSION
                .get_or_init(|| Mutex::new(MobileSession::default()))
                .lock()
                .map_err(|_| "solver session poisoned")?;
            if input == "reset" {
                *session = MobileSession::default();
                Ok("{}".into())
            } else {
                session.json(&input)
            }
        },
    ));
    let text = match reply {
        Ok(Ok(v)) => v,
        Ok(Err(error)) => {
            let retryable = error == snake2048_core::mobile::SCREEN_MISMATCH
                || error == snake2048_core::mobile::UNDO_MISMATCH;
            serde_json::json!({"error":error,"retryable":retryable}).to_string()
        }
        Err(_) => r#"{"error":"solver panic"}"#.into(),
    };
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_kz_snake2048_assistant_NativeSolver_solve(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let input: String = env.get_string(&input).map_err(|e| e.to_string())?.into();
        snake2048_core::protocol::solve_json(&input)
    }));
    let text = match reply {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => serde_json::json!({"error":error}).to_string(),
        Err(_) => r#"{"error":"solver panic"}"#.into(),
    };
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
