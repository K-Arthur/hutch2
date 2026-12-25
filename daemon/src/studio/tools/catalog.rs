//! JSON schemas for the Creator Studio agent tool catalog. The catalog is
//! descriptive metadata served at `GET /v1/studio/tools`; dispatch enforces the
//! same field names and action classes.

use crate::json::Json;

mod groups_a;
mod groups_b;
mod groups_c;

pub(super) fn list() -> Json {
    let mut tools = Vec::new();
    tools.extend(groups_a::group_0());
    tools.extend(groups_a::group_1());
    tools.extend(groups_a::group_2());
    tools.extend(groups_a::group_3());
    tools.extend(groups_b::group_4());
    tools.extend(groups_b::group_5());
    tools.extend(groups_b::group_6());
    tools.extend(groups_b::group_7());
    tools.extend(groups_c::group_8());
    Json::Array(tools)
}

pub(super) fn item_schema() -> Json {
    schema(
        vec![Json::string("plan_id"), Json::string("item_id")],
        vec![
            prop("plan_id", string_prop("Plan id")),
            prop("item_id", string_prop("Item id")),
        ],
    )
}

pub(super) fn tool(name: &str, description: &str, action_class: &str, input_schema: Json) -> Json {
    Json::object(vec![
        ("name", Json::string(name)),
        ("description", Json::string(description)),
        ("action_class", Json::string(action_class)),
        ("input_schema", input_schema),
    ])
}

pub(super) fn schema(required: Vec<Json>, properties: Vec<(String, Json)>) -> Json {
    Json::object(vec![
        ("type", Json::string("object")),
        ("required", Json::Array(required)),
        ("properties", Json::Object(properties)),
    ])
}

pub(super) fn prop(name: &str, schema: Json) -> (String, Json) {
    (name.to_string(), schema)
}

pub(super) fn string_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("string")),
        ("description", Json::string(description)),
    ])
}

pub(super) fn bool_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("boolean")),
        ("description", Json::string(description)),
    ])
}

pub(super) fn object_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("object")),
        ("description", Json::string(description)),
    ])
}

pub(super) fn array_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("array")),
        ("description", Json::string(description)),
    ])
}
