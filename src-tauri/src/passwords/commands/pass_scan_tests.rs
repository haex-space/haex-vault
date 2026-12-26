use serde_json::json;
use tauri::ipc::InvokeBody;

use super::image_bytes;

#[test]
fn an_image_arrives_as_raw_bytes_or_as_the_list_android_sends() {
    let raw = image_bytes(&InvokeBody::Raw(vec![0, 127, 255])).unwrap();
    let list = image_bytes(&InvokeBody::Json(json!([0, 127, 255]))).unwrap();
    assert_eq!(raw, [0, 127, 255]);
    assert_eq!(list, raw);
}

#[test]
fn a_body_that_is_no_list_of_bytes_is_refused() {
    for body in [json!({ "image": [1] }), json!([256]), json!("text")] {
        assert!(image_bytes(&InvokeBody::Json(body)).is_err());
    }
}
