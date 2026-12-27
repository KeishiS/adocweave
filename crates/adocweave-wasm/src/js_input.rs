use js_sys::{Array, JsString, Object, Reflect, Set};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::*;

use crate::AdocWeaveError;
use crate::request_conversion::invalid_request;

const MAX_DEPTH: u16 = 128;
const MAX_ARRAY_LENGTH: u32 = 20_000;
const MAX_OBJECT_KEYS: u32 = 20_000;
const MAX_TOTAL_NODES: u32 = 100_000;
const MAX_TOTAL_KEYS: u32 = 100_000;
const MAX_PROPERTY_NAME_UTF16_UNITS: u64 = 1_024;
const MAX_STRING_UTF16_UNITS: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_STRING_UTF16_UNITS: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_STRING_UTF8_BYTES: u64 = 32 * 1024 * 1024;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Array, js_name = isArray, catch)]
    fn checked_is_array(value: &JsValue) -> Result<bool, JsValue>;
}

#[derive(Default)]
struct Budget {
    nodes: u32,
    keys: u32,
    string_utf16_units: u64,
    string_utf8_bytes: u64,
}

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

struct Inspection {
    ancestors: Set,
    object_prototype: Object,
    array_prototype: Object,
    budget: Budget,
}

pub(crate) fn preflight(value: &JsValue) -> Result<JsValue, AdocWeaveError> {
    let mut inspection = Inspection {
        ancestors: Set::new(&JsValue::UNDEFINED),
        object_prototype: prototype_of(&Object::new().into())?,
        array_prototype: prototype_of(&Array::new().into())?,
        budget: Budget::default(),
    };
    snapshot(value, &mut inspection, 0, false, false)
}

fn snapshot(
    value: &JsValue,
    inspection: &mut Inspection,
    depth: u16,
    allow_null: bool,
    map_null_values: bool,
) -> Result<JsValue, AdocWeaveError> {
    if depth >= MAX_DEPTH {
        return Err(limit_error("request nesting depth"));
    }
    inspection.budget.nodes = inspection
        .budget
        .nodes
        .checked_add(1)
        .filter(|count| *count <= MAX_TOTAL_NODES)
        .ok_or_else(|| limit_error("request node count"))?;

    if value.is_string() {
        inspect_string(
            value.unchecked_ref(),
            MAX_STRING_UTF16_UNITS,
            &mut inspection.budget,
        )?;
        return Ok(value.clone());
    }
    if value.is_null() {
        return if allow_null {
            Ok(value.clone())
        } else {
            Err(invalid_request(
                "null is not allowed for this request field",
            ))
        };
    }
    if value.is_undefined() || value.as_bool().is_some() || value.as_f64().is_some() {
        return Ok(value.clone());
    }
    if value.is_symbol() || value.is_function() || !value.is_object() {
        return Err(invalid_request(
            "request contains an unsupported JavaScript value",
        ));
    }

    let is_array = checked_is_array(value)
        .map_err(|_| invalid_request("request object type could not be inspected"))?;
    if inspection.ancestors.has(value) {
        return Err(invalid_request("request must not contain a cycle"));
    }
    inspection.ancestors.add(value);
    let result = if is_array {
        snapshot_array(value, inspection, depth)
    } else {
        snapshot_object(value, inspection, depth, map_null_values)
    };
    inspection.ancestors.delete(value);
    result
}

fn inspect_string(
    value: &JsString,
    maximum_utf16_units: u64,
    budget: &mut Budget,
) -> Result<(), AdocWeaveError> {
    let utf16_units = u64::from(value.length());
    if utf16_units > maximum_utf16_units {
        return Err(limit_error("request string length"));
    }
    budget.string_utf16_units = budget
        .string_utf16_units
        .checked_add(utf16_units)
        .filter(|count| *count <= MAX_TOTAL_STRING_UTF16_UNITS)
        .ok_or_else(|| limit_error("request string length"))?;

    let utf8_bytes = char::decode_utf16(value.iter())
        .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER).len_utf8() as u64)
        .try_fold(0_u64, |total, bytes| total.checked_add(bytes))
        .ok_or_else(|| limit_error("request string bytes"))?;
    budget.string_utf8_bytes = budget
        .string_utf8_bytes
        .checked_add(utf8_bytes)
        .filter(|count| *count <= MAX_TOTAL_STRING_UTF8_BYTES)
        .ok_or_else(|| limit_error("request string bytes"))?;
    Ok(())
}

pub(crate) fn check_array_length(length: usize) -> Result<(), AdocWeaveError> {
    if length > MAX_ARRAY_LENGTH as usize {
        return Err(limit_error("request array length"));
    }
    Ok(())
}

fn snapshot_array(
    value: &JsValue,
    inspection: &mut Inspection,
    depth: u16,
) -> Result<JsValue, AdocWeaveError> {
    let prototype = prototype_of(value)?;
    if !Object::is(prototype.as_ref(), inspection.array_prototype.as_ref()) {
        return Err(invalid_request("request arrays must be plain arrays"));
    }
    let keys = own_string_keys(value, &mut inspection.budget, true)?;
    let length_key = JsValue::from_str("length");
    let length = data_property_value(value, &length_key, false)?
        .as_f64()
        .filter(|length| length.is_finite() && *length >= 0.0 && length.fract() == 0.0)
        .ok_or_else(|| invalid_request("request array length is invalid"))?;
    check_array_length(length as usize)?;
    let length = length as u32;
    let result = Array::new_with_length(length);
    let result_object: &Object = result.unchecked_ref();
    for (key, key_text) in keys {
        if key_text == "length" {
            continue;
        }
        key_text
            .parse::<u32>()
            .ok()
            .filter(|index| index.to_string() == key_text && *index < length)
            .ok_or_else(|| invalid_request("request arrays must not have custom properties"))?;
        let field = data_property_value(value, &key, true)?;
        let field = snapshot(&field, inspection, depth + 1, false, false)?;
        define_data_property(result_object, &key, &field)?;
    }
    Ok(result.into())
}

fn snapshot_object(
    value: &JsValue,
    inspection: &mut Inspection,
    depth: u16,
    map_null_values: bool,
) -> Result<JsValue, AdocWeaveError> {
    let prototype = prototype_of(value)?;
    let prototype_value: &JsValue = prototype.as_ref();
    if !prototype_value.is_null()
        && !Object::is(prototype_value, inspection.object_prototype.as_ref())
    {
        return Err(invalid_request("request objects must be plain objects"));
    }
    let keys = own_string_keys(value, &mut inspection.budget, false)?;
    let result = Object::new();
    for (key, key_text) in keys {
        let field = data_property_value(value, &key, true)?;
        if map_null_values && field.is_undefined() {
            return Err(invalid_request(
                "attribute map values must be strings or null",
            ));
        }
        let field = snapshot(
            &field,
            inspection,
            depth + 1,
            map_null_values || key_text == "bibliography",
            matches!(key_text.as_str(), "attributes" | "protectedAttributes"),
        )?;
        define_data_property(&result, &key, &field)?;
    }
    Ok(result.into())
}

fn own_string_keys(
    value: &JsValue,
    budget: &mut Budget,
    is_array: bool,
) -> Result<Vec<(JsValue, String)>, AdocWeaveError> {
    // ECMAScript has no lazy own-key API. Reflect.ownKeys necessarily creates the
    // complete key array; the property-count check bounds all subsequent WASM
    // traversal, string conversion, and snapshot allocation.
    let keys = Reflect::own_keys(value)
        .map_err(|_| invalid_request("request object keys could not be inspected"))?;
    // Reflect.ownKeys includes the non-configurable "length" of every
    // array. Its value is checked separately from the element count.
    let count = keys.length().saturating_sub(u32::from(is_array));
    if count > MAX_OBJECT_KEYS {
        return Err(limit_error("request object key count"));
    }
    budget.keys = budget
        .keys
        .checked_add(count)
        .filter(|count| *count <= MAX_TOTAL_KEYS)
        .ok_or_else(|| limit_error("request object key count"))?;

    let mut result = Vec::with_capacity(keys.length() as usize);
    for key in keys.iter() {
        if !key.is_string() {
            return Err(invalid_request(
                "request objects and arrays must not have symbol properties",
            ));
        }
        let key_string: &JsString = key.unchecked_ref();
        inspect_string(key_string, MAX_PROPERTY_NAME_UTF16_UNITS, budget)?;
        let key_text = key
            .as_string()
            .ok_or_else(|| invalid_request("request property name could not be read"))?;
        result.push((key, key_text));
    }
    Ok(result)
}

fn data_property_value(
    value: &JsValue,
    key: &JsValue,
    require_enumerable: bool,
) -> Result<JsValue, AdocWeaveError> {
    let descriptor = Reflect::get_own_property_descriptor(value.unchecked_ref::<Object>(), key)
        .map_err(|_| invalid_request("request property could not be inspected"))?;
    if descriptor.is_undefined() {
        return Err(invalid_request(
            "request property changed during inspection",
        ));
    }
    let descriptor_object: &Object = descriptor.unchecked_ref();
    let has_getter =
        !Reflect::get_own_property_descriptor(descriptor_object, &JsValue::from_str("get"))
            .map_err(|_| invalid_request("request property descriptor could not be read"))?
            .is_undefined();
    let has_setter =
        !Reflect::get_own_property_descriptor(descriptor_object, &JsValue::from_str("set"))
            .map_err(|_| invalid_request("request property descriptor could not be read"))?
            .is_undefined();
    if has_getter || has_setter {
        return Err(invalid_request(
            "request properties must be data properties",
        ));
    }
    if require_enumerable {
        let enumerable = Reflect::get(&descriptor, &JsValue::from_str("enumerable"))
            .map_err(|_| invalid_request("request property descriptor could not be read"))?;
        if enumerable.as_bool() != Some(true) {
            return Err(invalid_request("request properties must be enumerable"));
        }
    }
    Reflect::get(&descriptor, &JsValue::from_str("value"))
        .map_err(|_| invalid_request("request property descriptor could not be read"))
}

fn define_data_property(
    target: &Object,
    key: &JsValue,
    value: &JsValue,
) -> Result<(), AdocWeaveError> {
    let null = JsValue::NULL;
    let null_prototype: &Object = null.unchecked_ref();
    let descriptor = Object::create(null_prototype);
    for (name, property_value) in [
        ("value", value.clone()),
        ("writable", JsValue::TRUE),
        ("enumerable", JsValue::TRUE),
        ("configurable", JsValue::TRUE),
    ] {
        Reflect::set(&descriptor, &JsValue::from_str(name), &property_value)
            .map_err(|_| invalid_request("request snapshot could not be created"))?;
    }
    let defined = Reflect::define_property(target, key, &descriptor)
        .map_err(|_| invalid_request("request snapshot could not be created"))?;
    if !defined {
        return Err(invalid_request("request snapshot could not be created"));
    }
    Ok(())
}

fn prototype_of(value: &JsValue) -> Result<Object, AdocWeaveError> {
    Reflect::get_prototype_of(value)
        .map_err(|_| invalid_request("request object prototype could not be inspected"))
}

fn limit_error(resource: &str) -> AdocWeaveError {
    AdocWeaveError {
        code: "input-limit-exceeded".to_owned(),
        message: format!("{resource} exceeds the fixed WebAssembly boundary limit"),
    }
}
