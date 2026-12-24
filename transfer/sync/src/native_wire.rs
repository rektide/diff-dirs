//! Lossless native-path serde helpers compatible with `serde_json`.
//!
//! - [`path_utf8_or_units`] keeps ordinary UTF-8 paths readable as JSON strings while
//!   encoding non-UTF-8 native OS units (Unix raw bytes / Windows UTF-16 code units)
//!   as tagged `{ "platform": ..., "units": [...] }` objects.
//! - [`path`], [`path_vec`], [`os_string`], and [`os_string_vec`] always serialize
//!   tagged native units (used by `PartsV7` checkpoints) and accept either strings or
//!   tagged units on deserialization.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

#[derive(Serialize, Deserialize)]
#[serde(tag = "platform", content = "units", rename_all = "snake_case")]
enum NativeUnits {
    Unix(Vec<u8>),
    Windows(Vec<u16>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum NativeUnitsOrStr {
    Tagged(NativeUnits),
    Utf8(String),
}

fn encode_os(value: &OsStr) -> NativeUnits {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        NativeUnits::Unix(value.as_bytes().to_vec())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        NativeUnits::Windows(value.encode_wide().collect())
    }
    #[cfg(not(any(unix, windows)))]
    compile_error!("native path wire encoding supports Unix and Windows");
}

fn decode_os<E: de::Error>(wire: NativeUnitsOrStr) -> Result<OsString, E> {
    match wire {
        NativeUnitsOrStr::Utf8(s) => Ok(OsString::from(s)),
        NativeUnitsOrStr::Tagged(units) => match units {
            #[cfg(unix)]
            NativeUnits::Unix(bytes) => {
                use std::os::unix::ffi::OsStringExt;
                Ok(OsString::from_vec(bytes))
            }
            #[cfg(windows)]
            NativeUnits::Windows(wide) => {
                use std::os::windows::ffi::OsStringExt;
                Ok(OsString::from_wide(&wide))
            }
            _ => Err(E::custom("foreign native path platform")),
        },
    }
}

/// Lossless serde adapter for [`PathBuf`]: serializes valid UTF-8 paths as plain
/// strings and non-UTF-8 native paths as tagged native units; deserializes both.
pub mod path_utf8_or_units {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(utf8) = value.as_os_str().to_str() {
            utf8.serialize(serializer)
        } else {
            encode_os(value.as_os_str()).serialize(serializer)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let wire = NativeUnitsOrStr::deserialize(deserializer)?;
        decode_os(wire).map(PathBuf::from)
    }
}

#[cfg(feature = "experimental-continuation")]
pub mod path {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        encode_os(value.as_os_str()).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let wire = NativeUnitsOrStr::deserialize(deserializer)?;
        decode_os(wire).map(PathBuf::from)
    }
}

#[cfg(feature = "experimental-continuation")]
pub mod path_vec {
    use super::*;

    pub fn serialize<S: Serializer>(values: &[PathBuf], serializer: S) -> Result<S::Ok, S::Error> {
        let encoded: Vec<NativeUnits> = values.iter().map(|p| encode_os(p.as_os_str())).collect();
        encoded.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<PathBuf>, D::Error> {
        let wires = Vec::<NativeUnitsOrStr>::deserialize(deserializer)?;
        wires
            .into_iter()
            .map(|w| decode_os(w).map(PathBuf::from))
            .collect()
    }
}

#[cfg(feature = "experimental-continuation")]
pub mod os_string {
    use super::*;

    pub fn serialize<S: Serializer>(value: &OsStr, serializer: S) -> Result<S::Ok, S::Error> {
        encode_os(value).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<OsString, D::Error> {
        let wire = NativeUnitsOrStr::deserialize(deserializer)?;
        decode_os(wire)
    }
}

#[cfg(feature = "experimental-continuation")]
pub mod os_string_vec {
    use super::*;

    pub fn serialize<S: Serializer>(values: &[OsString], serializer: S) -> Result<S::Ok, S::Error> {
        let encoded: Vec<NativeUnits> = values.iter().map(|s| encode_os(s.as_os_str())).collect();
        encoded.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<OsString>, D::Error> {
        let wires = Vec::<NativeUnitsOrStr>::deserialize(deserializer)?;
        wires.into_iter().map(decode_os).collect()
    }
}
