//! 同步行中后来新增的可空字段（v3.2.0 起）：区分“缺省”与“显式为空”。
//!
//! 旧版本客户端或服务端不认识新字段，推送或返回的 JSON 里根本没有这个键。
//! 如果按普通 `Option` 处理，缺省会被当成“清空”，整行覆盖写入时把新版本写下的值抹掉。
//! 用 [`Presence`] 承载这类字段：缺省时由接收方保留自己库里的现值（[`Presence::inherit`]），
//! 只有显式的 `null` 才表示清空。
//!
//! 结构体字段写法：
//!
//! ```ignore
//! #[serde(default, skip_serializing_if = "Presence::is_absent")]
//! pub reminder_offsets: Presence<String>,
//! ```

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Presence<T> {
    /// 发送方没有带上这个字段（不认识它），接收方应保留现值。
    #[default]
    Absent,
    /// 显式为空。
    Null,
    Value(T),
}

impl<T> Presence<T> {
    pub fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }

    /// 读库得到的值：库里总是“有值或为空”，不会缺省。
    pub fn from_option(value: Option<T>) -> Self {
        match value {
            Some(value) => Self::Value(value),
            None => Self::Null,
        }
    }

    /// 写库用的值：缺省与显式为空都写成 NULL（缺省应先经 [`Presence::inherit`] 补齐）。
    pub fn as_option(&self) -> Option<&T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Absent | Self::Null => None,
        }
    }
}

impl<T: Clone> Presence<T> {
    /// 缺省时继承库里的现值；已有值或显式为空时保持不变。
    pub fn inherit(&mut self, existing: &Presence<T>) {
        if self.is_absent() {
            *self = existing.clone();
        }
    }

    pub fn to_option(&self) -> Option<T> {
        self.as_option().cloned()
    }
}

impl<T: Serialize> Serialize for Presence<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Value(value) => serializer.serialize_some(value),
            Self::Absent | Self::Null => serializer.serialize_none(),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Presence<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // 键存在时才会走到这里；键缺省由字段上的 `#[serde(default)]` 得到 `Absent`。
        Option::<T>::deserialize(deserializer).map(Self::from_option)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: String,
        #[serde(default, skip_serializing_if = "Presence::is_absent")]
        extra: Presence<String>,
    }

    #[test]
    fn missing_key_null_and_value_are_distinguished() {
        let absent: Row = serde_json::from_str(r#"{"id":"a"}"#).unwrap();
        assert_eq!(absent.extra, Presence::Absent);
        let null: Row = serde_json::from_str(r#"{"id":"a","extra":null}"#).unwrap();
        assert_eq!(null.extra, Presence::Null);
        let value: Row = serde_json::from_str(r#"{"id":"a","extra":"[60]"}"#).unwrap();
        assert_eq!(value.extra, Presence::Value("[60]".to_string()));
    }

    #[test]
    fn absent_is_omitted_and_null_is_written_out() {
        let absent = Row {
            id: "a".into(),
            extra: Presence::Absent,
        };
        assert_eq!(serde_json::to_string(&absent).unwrap(), r#"{"id":"a"}"#);
        let null = Row {
            id: "a".into(),
            extra: Presence::Null,
        };
        assert_eq!(
            serde_json::to_string(&null).unwrap(),
            r#"{"id":"a","extra":null}"#
        );
        let value = Row {
            id: "a".into(),
            extra: Presence::Value("{}".into()),
        };
        let json = serde_json::to_string(&value).unwrap();
        assert_eq!(json, r#"{"id":"a","extra":"{}"}"#);
        assert_eq!(serde_json::from_str::<Row>(&json).unwrap(), value);
    }

    #[test]
    fn only_absent_inherits_the_existing_value() {
        let existing = Presence::Value("[60]".to_string());
        let mut absent = Presence::Absent;
        absent.inherit(&existing);
        assert_eq!(absent, existing);

        let mut null = Presence::<String>::Null;
        null.inherit(&existing);
        assert_eq!(null, Presence::Null);

        let mut value = Presence::Value("[0]".to_string());
        value.inherit(&existing);
        assert_eq!(value, Presence::Value("[0]".to_string()));
    }

    #[test]
    fn database_round_trip_never_yields_absent() {
        assert_eq!(Presence::from_option(None::<String>), Presence::Null);
        assert_eq!(Presence::from_option(Some(1)).as_option().copied(), Some(1));
        assert_eq!(Presence::<i32>::Absent.as_option(), None);
    }
}
