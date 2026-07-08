use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn simulate(_json: &str) -> Result<String, JsValue> {
    Err(JsValue::from_str("not implemented"))
}
