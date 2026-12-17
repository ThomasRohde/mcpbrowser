//! Conversion at the manual tool runner boundary. The page owns full schema
//! validation. The inspector must not turn a JSON value into a quoted string.
use std::collections::HashSet;

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FieldKind {
    Text,
    Number,
    Integer,
    Boolean,
    Choice(Vec<Value>),
    Array,
    Object,
    Json,
}

#[derive(Debug)]
pub(crate) struct Field {
    pub name: String,
    pub kind: FieldKind,
    pub required: bool,
    pub description: Option<String>,
    // An explicitly supplied empty string is distinct from an unset input.
    preserve_empty: bool,
}

impl FieldKind {
    fn from_schema(prop: &Value, required: bool) -> Self {
        if let Some(options) = prop
            .get("enum")
            .and_then(Value::as_array)
            .filter(|v| !v.is_empty())
        {
            return Self::Choice(options.clone());
        }
        match prop.get("type").and_then(Value::as_str) {
            Some("array") => Self::Array,
            Some("object") => Self::Object,
            Some("integer") => Self::Integer,
            Some("number") => Self::Number,
            Some("boolean") if required => Self::Boolean,
            // An optional boolean has three states, including not supplied.
            Some("boolean") => Self::Choice(vec![Value::Bool(true), Value::Bool(false)]),
            Some("string") => Self::Text,
            Some("null") => Self::Json,
            _ if prop["type"].is_array()
                || ["$ref", "anyOf", "oneOf", "allOf"]
                    .iter()
                    .any(|k| prop.get(*k).is_some()) =>
            {
                Self::Json
            }
            _ if prop.get("items").is_some() || prop.get("prefixItems").is_some() => Self::Array,
            _ if prop.get("properties").is_some() || prop.get("additionalProperties").is_some() => {
                Self::Object
            }
            _ if prop["default"].is_array() || prop["default"].is_object() => Self::Json,
            _ => Self::Text,
        }
    }

    pub fn json_label(&self) -> Option<&'static str> {
        match self {
            Self::Array => Some("JSON array"),
            Self::Object => Some("JSON object"),
            Self::Json => Some("JSON value"),
            _ => None,
        }
    }

    fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::Array => value.is_array(),
            Self::Object => value.is_object(),
            Self::Json => true,
            Self::Integer => value.is_i64() || value.is_u64(),
            Self::Number => value.is_number(),
            Self::Boolean => value.is_boolean(),
            Self::Choice(options) => options.contains(value),
            Self::Text => value.is_string(),
        }
    }
}

impl Field {
    pub fn choice(&self, index: Option<usize>) -> Result<Option<Value>, String> {
        let FieldKind::Choice(choices) = &self.kind else {
            return Err(format!("{} is not a choice.", self.name));
        };
        match index {
            Some(i) if i < choices.len() => Ok(Some(choices[i].clone())),
            None if !self.required => Ok(None),
            _ => Err(format!("Select a value for {}.", self.name)),
        }
    }

    pub fn choice_labels(&self) -> Vec<String> {
        let FieldKind::Choice(choices) = &self.kind else {
            return Vec::new();
        };
        let mut labels = Vec::new();
        if !self.required {
            labels.push("Unset".into());
        }
        let plain = choices.iter().all(|v| v.is_string());
        labels.extend(choices.iter().map(|value| match value {
            Value::String(s) if plain && !s.is_empty() && s != "Unset" => s.clone(),
            other => other.to_string(),
        }));
        labels
    }

    pub fn display_text(&self, value: Option<&Value>) -> String {
        match value {
            None => String::new(),
            Some(Value::String(s)) if self.kind == FieldKind::Text => s.clone(),
            Some(v) => v.to_string(),
        }
    }

    // Only the schema selects JSON parsing. A string such as "[1]" is literal text.
    pub fn parse_text(&self, raw: &str) -> Result<Option<Value>, String> {
        if self.kind == FieldKind::Text {
            return Ok((self.required || self.preserve_empty || !raw.is_empty())
                .then(|| Value::String(raw.into())));
        }
        if raw.trim().is_empty() {
            return if self.required {
                Err(format!("{} is required.", self.name))
            } else {
                Ok(None)
            };
        }
        let expected = match self.kind {
            FieldKind::Integer => "an integer",
            FieldKind::Number => "a number",
            FieldKind::Array => "a JSON array in [ ]",
            FieldKind::Object => "a JSON object in { }",
            _ => "a JSON value",
        };
        let value: Value = serde_json::from_str(raw)
            .map_err(|err| format!("{} needs {expected}. {err}", self.name))?;
        if !self.kind.accepts(&value) {
            return Err(format!("{} needs {expected}.", self.name));
        }
        Ok(Some(value))
    }
}

pub(crate) fn fields(schema: &Value, args: &Value) -> Vec<Field> {
    let required: HashSet<_> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut fields = Vec::new();
    if let Some(props) = schema["properties"].as_object() {
        for (name, prop) in props {
            let required = required.contains(name.as_str());
            fields.push(Field {
                name: name.clone(),
                preserve_empty: args.get(name).and_then(Value::as_str) == Some(""),
                kind: FieldKind::from_schema(prop, required),
                required,
                description: prop["description"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            });
        }
    }
    fields.sort_by(|a, b| {
        b.required
            .cmp(&a.required)
            .then_with(|| a.name.cmp(&b.name))
    });
    fields
}

pub(crate) fn parse_json_args(raw: &str) -> Result<Value, String> {
    if raw.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }
    let value: Value =
        serde_json::from_str(raw).map_err(|err| format!("Invalid JSON arguments. {err}"))?;
    if !value.is_object() {
        return Err("Tool arguments must be a JSON object in { }.".into());
    }
    Ok(value)
}

/// Never drop arguments from a trace or a hand-edited JSON object on a mode change.
pub(crate) fn check_form_source(fields: &[Field], args: &Value) -> Result<(), String> {
    let Some(map) = args.as_object() else {
        return Err("Form needs a JSON object.".into());
    };
    for field in fields {
        if field.required
            && !map.contains_key(&field.name)
            && matches!(field.kind, FieldKind::Text | FieldKind::Boolean)
        {
            return Err(format!(
                "Add {} in JSON before switching to Form.",
                field.name
            ));
        }
    }
    for (name, value) in map {
        let Some(field) = fields.iter().find(|f| f.name == *name) else {
            return Err(format!(
                "Keep editing in JSON. Form has no field for {name}."
            ));
        };
        if !field.kind.accepts(value) {
            return Err(format!("Check the type of {name} or keep editing in JSON."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields(schema: &Value) -> Vec<Field> {
        super::fields(schema, &json!({}))
    }

    #[test]
    fn extract_schema_fields_handles_types_enums_and_required_order() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "maxPrice": { "type": "number", "description": "Maximum USD price" },
                "category": { "type": "string", "enum": ["all", "headphones", "speakers"] },
                "inStockOnly": { "type": "boolean", "default": true },
                "qty": { "type": "integer", "default": 1 }
            },
            "required": ["category", "qty"]
        });

        let fields = fields(&schema);
        assert_eq!(fields.len(), 4);
        assert!(fields[0].required);
        assert_eq!(fields[0].name, "category");
        assert!(matches!(fields[0].kind, FieldKind::Choice(ref v) if v.len() == 3));
        assert!(fields[1].required);
        assert_eq!(fields[1].name, "qty");
        assert_eq!(fields[1].kind, FieldKind::Integer);
        assert!(!fields[2].required);
        assert_eq!(fields[2].name, "inStockOnly");
        assert_eq!(
            fields[2].kind,
            FieldKind::Choice(vec![json!(true), json!(false)])
        );
        assert!(!fields[3].required);
        assert_eq!(fields[3].name, "maxPrice");
        assert_eq!(fields[3].kind, FieldKind::Number);
    }

    #[test]
    fn clearance_arguments_are_a_real_string_array_and_a_number() {
        let f = fields(&json!({
            "properties": {
                "partIds": {"type":"array","items":{"type":"string"},"minItems":1},
                "paddingMm": {"type":"number"}
            },
            "required":["partIds"]
        }));
        let args = json!({
            "partIds": f[0].parse_text(r#"["pump","candle"]"#).unwrap(),
            "paddingMm": f[1].parse_text("2").unwrap()
        });
        assert_eq!(args, json!({"partIds":["pump","candle"],"paddingMm":2}));
        assert_eq!(f[1].parse_text(" ").unwrap(), None);
        check_form_source(&f, &args).unwrap();
    }

    #[test]
    fn nested_values_survive_both_editors() {
        let f = fields(&json!({"properties":{
            "steps":{"type":"array","items":{"type":"object"}},
            "config":{"type":"object"},
            "name":{"type":"string"},
            "mode":{"anyOf":[{"type":"array"},{"type":"null"}]}
        }}));
        let input = json!({
            "steps":[{"add":[{"id":"row","values":{"count":8,"enabled":false}}]}],
            "config":{"offset":[-1,2.25,0],"note":"a\nb","extra":null},
            "name":"[1,2]",
            "mode":null
        });
        let args = parse_json_args(&input.to_string()).unwrap();
        check_form_source(&f, &args).unwrap();
        for field in &f {
            let value = &args[&field.name];
            let encoded = field.display_text(Some(value));
            assert_eq!(field.parse_text(&encoded).unwrap().as_ref(), Some(value));
        }
    }

    #[test]
    fn missing_inputs_are_distinct_from_explicit_empty_values() {
        let f = fields(&json!({"properties":{
            "ids":{"type":"array"},
            "options":{"type":"object"},
            "quantity":{"type":"integer"},
            "selected":{"type":"boolean"}
        }}));
        for field in &f[..3] {
            assert_eq!(field.parse_text("  \n").unwrap(), None);
        }
        assert_eq!(f[0].parse_text("[]").unwrap(), Some(json!([])));
        assert_eq!(f[1].parse_text("{}").unwrap(), Some(json!({})));
        assert_eq!(f[2].parse_text("0").unwrap(), Some(json!(0)));
        assert_eq!(f[3].choice(None).unwrap(), None);
        assert_eq!(f[3].choice(Some(1)).unwrap(), Some(json!(false)));
    }

    #[test]
    fn invalid_arguments_identify_the_field_and_stop_conversion() {
        let f = fields(
            &json!({"properties":{"ids":{"type":"array"},"params":{"type":"object"},"qty":{"type":"integer"}},"required":["ids"]}),
        );
        for raw in ["", "  ", "null", "{}", r#""[1]""#, "[1,"] {
            assert!(f[0].parse_text(raw).unwrap_err().contains("ids"));
        }
        let err = f[1].parse_text("{\n\"x\": }").unwrap_err();
        assert!(err.contains("params") && err.contains("line 2"));
        assert!(f[1].parse_text("[1]").is_err());
        assert!(f[2].parse_text("3.5").is_err());
        assert!(parse_json_args("[").is_err());
        assert!(parse_json_args("[]").is_err());
        assert!(check_form_source(&f, &json!({"ids":"[]"})).is_err());
        assert!(check_form_source(&f, &json!({"ids":["a"],"extra":1})).is_err());
    }

    #[test]
    fn omitted_text_and_an_explicit_empty_string_roundtrip_separately() {
        let schema = json!({"properties":{"q":{"type":"string"}}});
        for args in [json!({}), json!({"q":""}), json!({"q":"one\ntwo"})] {
            let f = super::fields(&schema, &args);
            check_form_source(&f, &args).unwrap();
            let text = f[0].display_text(args.get("q"));
            assert_eq!(f[0].parse_text(&text).unwrap().as_ref(), args.get("q"));
        }
    }

    #[test]
    fn choice_values_are_selected_by_index_and_retain_their_types() {
        let f = fields(&json!({"properties":{"x":{"enum":[2,"2",false,null]}}}));
        assert_eq!(
            f[0].choice_labels(),
            vec!["Unset", "2", "\"2\"", "false", "null"]
        );
        assert_eq!(f[0].choice(Some(0)).unwrap(), Some(json!(2)));
        assert_eq!(f[0].choice(Some(1)).unwrap(), Some(json!("2")));
        assert_eq!(f[0].choice(Some(3)).unwrap(), Some(Value::Null));
        assert_eq!(f[0].choice(None).unwrap(), None);
    }
}
