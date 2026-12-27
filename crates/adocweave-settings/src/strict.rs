//! Extra constraints shared by the JSON and WebAssembly inputs.
use std::collections::{BTreeMap, btree_map::Entry};
use std::fmt;
use std::marker::PhantomData;

use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

/// An omitted field is unset. An explicitly supplied field must have its declared type.
pub(crate) fn present<'de, D, T>(input: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(input).map(Some)
}

/// A derived struct also accepts a positional sequence. Route deserialization
/// through a map so arrays never turn into settings and unknown keys stay visible.
pub(crate) struct Object<T>(pub PhantomData<T>);

macro_rules! object {
    ($ty:ty) => {
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                input.deserialize_any($crate::strict::Object::<Self>(std::marker::PhantomData))
            }
        }

        impl<'de> serde::de::Visitor<'de> for $crate::strict::Object<$ty> {
            type Value = $ty;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(self, map: M) -> Result<$ty, M::Error> {
                <$ty>::deserialize(serde::de::value::MapAccessDeserializer::new(map))
            }
        }
    };
}
pub(crate) use object;

// Serde rejects repeated struct fields. Dynamic keys such as rule names
// require the same check before insertion, including escaped JSON keys.
pub(crate) fn entries<'de, D, V>(input: D) -> Result<Option<BTreeMap<String, V>>, D::Error>
where
    D: Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Entries<V>(PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for Entries<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object with unique keys")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut values = BTreeMap::new();
            while let Some(key) = map.next_key::<String>()? {
                let Entry::Vacant(entry) = values.entry(key) else {
                    return Err(M::Error::custom("duplicate key"));
                };
                entry.insert(map.next_value()?);
            }
            Ok(values)
        }
    }
    input.deserialize_any(Entries(PhantomData)).map(Some)
}

// Without a string check, Serde also accepts {"strict": null} as a unit variant.
macro_rules! string {
    ($ty:ty) => {
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                let name = <String as serde::Deserialize>::deserialize(input)?;
                Self::deserialize(serde::de::value::StringDeserializer::new(name))
            }
        }
    };
}
pub(crate) use string;

macro_rules! serializable {
    ($ty:ty) => {
        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                Self::serialize(self, serializer)
            }
        }
    };
}
pub(crate) use serializable;
