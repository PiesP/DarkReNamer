//! Stable cache keys for shell icons requested with use-file-attributes.

use std::collections::HashMap;

use darknamer_core::LegacyText;

/// Maximum number of shell icon classes retained by the UI process.
pub const MAX_ICON_CACHE_ENTRIES: usize = 256;

/// Maximum number of folded UTF-16 code units stored inline in [`IconCacheKey`].
const MAX_INLINE_EXTENSION_UNITS: usize = 10;

/// Directory or case-folded extension icon class.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum IconCacheKey {
    /// Shared directory icon.
    Directory,
    /// Shared file-without-extension icon.
    FileWithoutExtension,
    /// Case-folded extension (including its leading dot) stored inline.
    ShortExtension {
        len: u8,
        units: [u16; MAX_INLINE_EXTENSION_UNITS],
    },
    /// Case-folded extension including its leading dot.
    Extension(Box<[u16]>),
}

/// Derives the bounded icon cache key from an exact legacy name.
#[must_use]
pub fn icon_cache_key(name: &LegacyText, is_directory: bool) -> IconCacheKey {
    if is_directory {
        return IconCacheKey::Directory;
    }
    let Some(dot) = name.units().iter().rposition(|unit| *unit == b'.' as u16) else {
        return IconCacheKey::FileWithoutExtension;
    };
    if dot + 1 >= name.len() {
        return IconCacheKey::FileWithoutExtension;
    }
    let extension = &name.units()[dot..];
    if extension.len() <= MAX_INLINE_EXTENSION_UNITS && extension.iter().all(|&u| u < 0x80) {
        let mut units = [0_u16; MAX_INLINE_EXTENSION_UNITS];
        for (dst, &unit) in units.iter_mut().zip(extension) {
            *dst = if (b'A' as u16..=b'Z' as u16).contains(&unit) {
                unit + 32
            } else {
                unit
            };
        }
        return IconCacheKey::ShortExtension {
            len: extension.len() as u8,
            units,
        };
    }
    let mut folded = Vec::with_capacity(extension.len());
    for decoded in std::char::decode_utf16(extension.iter().copied()) {
        match decoded {
            Ok(character) => {
                for lower in character.to_lowercase() {
                    let mut units = [0_u16; 2];
                    folded.extend_from_slice(lower.encode_utf16(&mut units));
                }
            }
            Err(error) => folded.push(error.unpaired_surrogate()),
        }
    }
    if folded.len() <= MAX_INLINE_EXTENSION_UNITS {
        let mut units = [0_u16; MAX_INLINE_EXTENSION_UNITS];
        units[..folded.len()].copy_from_slice(&folded);
        IconCacheKey::ShortExtension {
            len: folded.len() as u8,
            units,
        }
    } else {
        IconCacheKey::Extension(folded.into_boxed_slice())
    }
}

impl IconCacheKey {
    /// Returns one representative exact string for `SHGetFileInfoW`.
    #[must_use]
    pub fn lookup_text(&self) -> LegacyText {
        match self {
            Self::Directory => LegacyText::from("folder"),
            Self::FileWithoutExtension => LegacyText::from("file"),
            Self::ShortExtension { len, units } => {
                lookup_text_for_extension(&units[..usize::from(*len)])
            }
            Self::Extension(extension) => lookup_text_for_extension(extension),
        }
    }
}

fn lookup_text_for_extension(extension: &[u16]) -> LegacyText {
    let mut units = Vec::with_capacity(4 + extension.len());
    units.extend_from_slice(&[b'f' as u16, b'i' as u16, b'l' as u16, b'e' as u16]);
    units.extend_from_slice(extension);
    LegacyText::from_units(units)
}

/// Stores a shell image-list index without allowing extension churn to grow
/// the process cache indefinitely. Evicted indices remain owned by the shared
/// shell image list and can be looked up again when needed.
pub fn cache_icon_index(cache: &mut HashMap<IconCacheKey, i32>, key: IconCacheKey, index: i32) {
    if !cache.contains_key(&key) && cache.len() >= MAX_ICON_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert(key, index);
}
