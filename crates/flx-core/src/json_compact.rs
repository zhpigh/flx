//! Compact JSON builders & strict `&Value` object readers that avoid `serde_json::json!`
//! inline expansion, `serde_json::value::ser::Serializer`, and `Value` `Deserializer` bloat.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::safety::GuardrailError;

#[inline(never)]
fn finish_ser_to_val(buf: Vec<u8>) -> Value {
    std::str::from_utf8(&buf)
        .ok()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null)
}

#[doc(hidden)]
pub trait ErasedSerialize {
    fn erase_serialize(
        &self,
        ser: &mut serde_json::Serializer<&mut Vec<u8>>,
    ) -> serde_json::Result<()>;
}

impl<T: Serialize + ?Sized> ErasedSerialize for T {
    fn erase_serialize(
        &self,
        ser: &mut serde_json::Serializer<&mut Vec<u8>>,
    ) -> serde_json::Result<()> {
        self.serialize(ser)
    }
}

#[inline(never)]
fn serialize_erased_to_val(v: &dyn ErasedSerialize) -> Value {
    let mut buf = Vec::with_capacity(64);
    let mut ser = serde_json::Serializer::new(&mut buf);
    if v.erase_serialize(&mut ser).is_ok() {
        finish_ser_to_val(buf)
    } else {
        Value::Null
    }
}

#[inline(never)]
fn serialize_erased_pretty(v: &dyn ErasedSerialize) -> Result<String, serde_json::Error> {
    let mut buf = Vec::with_capacity(128);
    let mut ser = serde_json::Serializer::new(&mut buf);
    v.erase_serialize(&mut ser)?;
    let s = std::str::from_utf8(&buf).map_err(|e| serde::ser::Error::custom(e.to_string()))?;
    let val: Value = serde_json::from_str(s)?;
    serde_json::to_string_pretty(&val)
}

/// Convert `T: Serialize` into `Value` via `CompactFormatter` without monomorphizing
/// `serde_json::value::ser::Serializer` or duplicating `Vec`/`Serializer` setup per type.
pub fn to_json_value<T: Serialize>(v: &T) -> Value {
    serialize_erased_to_val(v)
}

/// Serialize `T: Serialize` as pretty-printed JSON by routing through `CompactFormatter` -> `Value`
/// so `serde_json::ser::PrettyFormatter` is only monomorphized once (for `Value`).
pub fn to_pretty_json_string<T: Serialize>(v: &T) -> Result<String, serde_json::Error> {
    serialize_erased_pretty(v)
}

/// Serialize `T: Serialize` as pretty-printed JSON bytes using the single `PrettyFormatter` path.
pub fn to_pretty_json_vec<T: Serialize>(v: &T) -> Result<Vec<u8>, serde_json::Error> {
    serialize_erased_pretty(v).map(String::into_bytes)
}

/// Short alias for `to_json_value` for concise `jobj!` field expressions.
pub fn jval<T: Serialize>(v: &T) -> Value {
    to_json_value(v)
}

#[inline(never)]
fn stringify_value(v: &Value) -> Result<String, serde_json::Error> {
    serde_json::to_string(v)
}

/// Deserialize `T` from `&Value` via `StrRead` instead of monomorphizing the `Value` deserializer.
pub fn from_json_value<T: DeserializeOwned>(v: &Value) -> Result<T, serde_json::Error> {
    let s = stringify_value(v)?;
    serde_json::from_str(&s)
}

/// Build an empty JSON object `{}` in a single non-generic function.
#[inline(never)]
pub fn json_empty_obj() -> Value {
    Value::Object(Map::new())
}

/// Build a JSON object from `(key, Value)` pairs without inline `Map::insert` / `.unwrap()` bloat.
#[inline(never)]
pub fn json_obj(pairs: &mut [(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (k, v) in pairs.iter_mut() {
        map.insert((*k).to_string(), std::mem::take(v));
    }
    Value::Object(map)
}

/// Build a JSON object directly from `(key, &dyn ErasedSerialize)` pairs in a single non-generic
/// call, eliminating per-field `Value` stack slots, per-field calls, and `Value` drop glue.
#[inline(never)]
pub fn json_obj_erased(pairs: &[(&str, &dyn ErasedSerialize)]) -> Value {
    let mut buf = Vec::with_capacity(32 + pairs.len() * 24);
    buf.push(b'{');
    for (idx, &(k, v)) in pairs.iter().enumerate() {
        if idx > 0 {
            buf.push(b',');
        }
        let mut ser = serde_json::Serializer::new(&mut buf);
        if k.serialize(&mut ser).is_err() {
            return Value::Null;
        }
        buf.push(b':');
        let start = buf.len();
        let mut ser = serde_json::Serializer::new(&mut buf);
        if v.erase_serialize(&mut ser).is_err() {
            buf.truncate(start);
            buf.extend_from_slice(b"null");
        }
    }
    buf.push(b'}');
    finish_ser_to_val(buf)
}

/// Build a JSON array directly from `&[&dyn ErasedSerialize]` in a single non-generic call.
#[inline(never)]
pub fn json_arr_erased(items: &[&dyn ErasedSerialize]) -> Value {
    let mut buf = Vec::with_capacity(16 + items.len() * 16);
    buf.push(b'[');
    for (idx, &v) in items.iter().enumerate() {
        if idx > 0 {
            buf.push(b',');
        }
        let start = buf.len();
        let mut ser = serde_json::Serializer::new(&mut buf);
        if v.erase_serialize(&mut ser).is_err() {
            buf.truncate(start);
            buf.extend_from_slice(b"null");
        }
    }
    buf.push(b']');
    finish_ser_to_val(buf)
}

/// Drop-in compact replacement for `serde_json::json!` that routes through `json_obj_erased`
/// (`CompactFormatter`), eliminating `value::ser::Serializer` and per-field `Value` drop glue
/// across hundreds of RPC call sites.
#[macro_export]
macro_rules! cjson {
    ({}) => {
        $crate::json_compact::json_empty_obj()
    };
    ({ $($k:literal : $v:expr),* $(,)? }) => {{
        let __v = $crate::json_compact::json_obj_erased(&[$(($k, &($v) as &dyn $crate::json_compact::ErasedSerialize)),*]);
        __v
    }};
    ([ $($v:expr),* $(,)? ]) => {{
        let __v = $crate::json_compact::json_arr_erased(&[$(&($v) as &dyn $crate::json_compact::ErasedSerialize),*]);
        __v
    }};
    ($v:expr) => {
        $crate::json_compact::to_json_value(&$v)
    };
}

/// Non-generic strict reader over `&serde_json::Map<String, Value>` for zero-serde RPC DTO parsing.
#[derive(Debug, Clone, Copy)]
pub struct JsonObj<'a> {
    map: Option<&'a Map<String, Value>>,
}

impl<'a> JsonObj<'a> {
    #[inline(never)]
    pub fn from_value(v: &'a Value, allow_null: bool) -> Result<Self, GuardrailError> {
        match v {
            Value::Null if allow_null => Ok(Self { map: None }),
            Value::Object(m) => Ok(Self { map: Some(m) }),
            _ => Err(GuardrailError::invalid_argument(
                "params",
                "expected JSON object",
            )),
        }
    }

    pub fn raw_map(&self) -> Option<&'a Map<String, Value>> {
        self.map
    }

    pub fn get(&self, key: &str) -> Option<&'a Value> {
        self.map.and_then(|m| m.get(key))
    }

    /// Fail-closed `deny_unknown_fields` check ignoring optional metadata keys.
    #[inline(never)]
    pub fn deny_unknown(&self, allowed: &[&str], ignored: &[&str]) -> Result<(), GuardrailError> {
        if let Some(m) = self.map {
            for k in m.keys() {
                let ks = k.as_str();
                if !allowed.contains(&ks) && !ignored.contains(&ks) {
                    return Err(GuardrailError::invalid_argument(
                        "params",
                        &format!("unknown field `{ks}`"),
                    ));
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub fn req_str(&self, key: &str) -> Result<String, GuardrailError> {
        match self.get(key) {
            Some(Value::String(s)) => Ok(s.clone()),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                &format!("field `{key}` must be a string"),
            )),
            None => Err(GuardrailError::invalid_argument(
                key,
                &format!("missing field `{key}`"),
            )),
        }
    }

    #[inline(never)]
    pub fn opt_str(&self, key: &str) -> Result<Option<String>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                &format!("field `{key}` must be a string"),
            )),
        }
    }

    #[inline(never)]
    pub fn req_bool(&self, key: &str) -> Result<bool, GuardrailError> {
        match self.get(key) {
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                &format!("field `{key}` must be a boolean"),
            )),
            None => Err(GuardrailError::invalid_argument(
                key,
                &format!("missing field `{key}`"),
            )),
        }
    }

    #[inline(never)]
    pub fn opt_bool(&self, key: &str) -> Result<Option<bool>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                &format!("field `{key}` must be a boolean"),
            )),
        }
    }

    #[inline(never)]
    pub fn req_u16(&self, key: &str) -> Result<u16, GuardrailError> {
        match self.get(key) {
            Some(v) => v
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(|| {
                    GuardrailError::invalid_argument(
                        key,
                        &format!("field `{key}` must be a u16 integer"),
                    )
                }),
            None => Err(GuardrailError::invalid_argument(
                key,
                &format!("missing field `{key}`"),
            )),
        }
    }

    #[inline(never)]
    pub fn opt_u16(&self, key: &str) -> Result<Option<u16>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .map(Some)
                .ok_or_else(|| {
                    GuardrailError::invalid_argument(
                        key,
                        &format!("field `{key}` must be a u16 integer"),
                    )
                }),
        }
    }

    #[inline(never)]
    pub fn req_u32(&self, key: &str) -> Result<u32, GuardrailError> {
        match self.get(key) {
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| GuardrailError::invalid_argument(key, "expected u32")),
            None => Err(GuardrailError::invalid_argument(key, "missing u32")),
        }
    }

    #[inline(never)]
    pub fn req_u64(&self, key: &str) -> Result<u64, GuardrailError> {
        match self.get(key) {
            Some(v) => v
                .as_u64()
                .ok_or_else(|| GuardrailError::invalid_argument(key, "expected u64")),
            None => Err(GuardrailError::invalid_argument(key, "missing u64")),
        }
    }

    #[inline(never)]
    pub fn opt_u64(&self, key: &str) -> Result<Option<u64>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .map(Some)
                .ok_or_else(|| GuardrailError::invalid_argument(key, "expected u64")),
        }
    }

    #[inline(never)]
    pub fn req_str_vec(&self, key: &str) -> Result<Vec<String>, GuardrailError> {
        match self.get(key) {
            Some(Value::Array(arr)) => parse_str_vec(key, arr),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                &format!("field `{key}` must be a string array"),
            )),
            None => Err(GuardrailError::invalid_argument(
                key,
                &format!("missing field `{key}`"),
            )),
        }
    }

    #[inline(never)]
    pub fn opt_str_vec(&self, key: &str) -> Result<Option<Vec<String>>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(arr)) => parse_str_vec(key, arr).map(Some),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                "expected string array",
            )),
        }
    }

    #[inline(never)]
    pub fn opt_array(&self, key: &str) -> Result<Option<&'a [Value]>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Array(arr)) => Ok(Some(arr.as_slice())),
            Some(_) => Err(GuardrailError::invalid_argument(key, "expected JSON array")),
        }
    }

    #[inline(never)]
    pub fn opt_object(&self, key: &str) -> Result<Option<&'a Map<String, Value>>, GuardrailError> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Object(map)) => Ok(Some(map)),
            Some(_) => Err(GuardrailError::invalid_argument(
                key,
                "expected JSON object",
            )),
        }
    }
}

#[inline(never)]
fn parse_str_vec(key: &str, arr: &[Value]) -> Result<Vec<String>, GuardrailError> {
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else {
            return Err(GuardrailError::invalid_argument(
                key,
                &format!("field `{key}` elements must be strings"),
            ));
        };
        out.push(s.to_string());
    }
    Ok(out)
}
