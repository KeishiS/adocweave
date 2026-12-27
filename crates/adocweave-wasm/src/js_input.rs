use js_sys::JsString;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::*;

use crate::AdocWeaveError;
use crate::request_conversion::invalid_request;

const MAX_ARRAY_LENGTH: usize = 20_000;

// Bound allocation before copying a JavaScript string. The shared parser
// checks its exact UTF-8 byte length, which can exceed its UTF-16 length.
pub(crate) fn config_text(value: &JsValue) -> Result<String, AdocWeaveError> {
    if !value.is_string() {
        return Err(invalid_request("parseConfig requires a string"));
    }
    let text: &JsString = value.unchecked_ref();
    if text.length() as usize > adocweave_settings::MAX_CONFIG_BYTES {
        return Err(limit_error("configuration length"));
    }
    char::decode_utf16(text.iter())
        .collect::<Result<String, _>>()
        .map_err(|_| AdocWeaveError {
            code: "invalid-config".to_owned(),
            message: "configuration contains invalid UTF-16".to_owned(),
        })
}

pub(crate) fn check_array_length(length: usize) -> Result<(), AdocWeaveError> {
    if length > MAX_ARRAY_LENGTH {
        return Err(limit_error("request array length"));
    }
    Ok(())
}

fn limit_error(resource: &str) -> AdocWeaveError {
    AdocWeaveError {
        code: "input-limit-exceeded".to_owned(),
        message: format!("{resource} exceeds the fixed WebAssembly boundary limit"),
    }
}
