use serde_json::Value;

use crate::error::AppError;

pub async fn execute_usage_script(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
) -> Result<Value, AppError> {
    varyai_usage_script::execute_usage_script(
        script_code,
        api_key,
        base_url,
        timeout_secs,
        access_token,
        user_id,
        template_type,
    )
    .await
    .map_err(|err| AppError::localized(err.key, err.zh, err.en))
}
