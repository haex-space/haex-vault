//! Reads the GGUF header bytes far enough to find the context length.

// ---------------------------------------------------------------------
// GGUF header parsing (research.md Entscheidung 9 — Range-Request fallback)
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(super) enum GgufValueType {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    Bool,
    String,
    Array,
    U64,
    I64,
    F64,
}

pub(super) fn value_type_from_u32(v: u32) -> Option<GgufValueType> {
    Some(match v {
        0 => GgufValueType::U8,
        1 => GgufValueType::I8,
        2 => GgufValueType::U16,
        3 => GgufValueType::I16,
        4 => GgufValueType::U32,
        5 => GgufValueType::I32,
        6 => GgufValueType::F32,
        7 => GgufValueType::Bool,
        8 => GgufValueType::String,
        9 => GgufValueType::Array,
        10 => GgufValueType::U64,
        11 => GgufValueType::I64,
        12 => GgufValueType::F64,
        _ => return None,
    })
}

pub(super) fn read_u32(buf: &[u8], pos: usize) -> Option<u32> {
    let end = pos.checked_add(4)?;
    if end > buf.len() {
        return None;
    }
    Some(u32::from_le_bytes(buf[pos..end].try_into().ok()?))
}

pub(super) fn read_u64(buf: &[u8], pos: usize) -> Option<u64> {
    let end = pos.checked_add(8)?;
    if end > buf.len() {
        return None;
    }
    Some(u64::from_le_bytes(buf[pos..end].try_into().ok()?))
}

/// Reads a GGUF string (`u64` length prefix + UTF-8 bytes) at `pos`.
pub(super) fn read_gguf_string(buf: &[u8], pos: usize) -> Option<(String, usize)> {
    let len = read_u64(buf, pos)? as usize;
    let start = pos.checked_add(8)?;
    let end = start.checked_add(len)?;
    if end > buf.len() {
        return None;
    }
    Some((String::from_utf8_lossy(&buf[start..end]).into_owned(), end))
}

/// Reads one typed KV value at `pos`. Returns its integer interpretation
/// when the type is an integer scalar (the only shape `*.context_length`
/// uses in practice) and, always, the position immediately after the
/// value — every branch advances correctly even for types the caller does
/// not care about, so scanning can skip past unrelated keys.
pub(super) fn read_value(
    buf: &[u8],
    pos: usize,
    ty: GgufValueType,
) -> Option<(Option<u64>, usize)> {
    match ty {
        GgufValueType::U8 | GgufValueType::I8 | GgufValueType::Bool => {
            let end = pos.checked_add(1)?;
            if end > buf.len() {
                return None;
            }
            Some((Some(buf[pos] as u64), end))
        }
        GgufValueType::U16 | GgufValueType::I16 => {
            let end = pos.checked_add(2)?;
            if end > buf.len() {
                return None;
            }
            let v = u16::from_le_bytes(buf[pos..end].try_into().ok()?);
            Some((Some(v as u64), end))
        }
        GgufValueType::U32 | GgufValueType::I32 => {
            let end = pos.checked_add(4)?;
            if end > buf.len() {
                return None;
            }
            let v = u32::from_le_bytes(buf[pos..end].try_into().ok()?);
            Some((Some(v as u64), end))
        }
        GgufValueType::F32 => {
            let end = pos.checked_add(4)?;
            if end > buf.len() {
                return None;
            }
            Some((None, end))
        }
        GgufValueType::U64 | GgufValueType::I64 => {
            let end = pos.checked_add(8)?;
            if end > buf.len() {
                return None;
            }
            let v = u64::from_le_bytes(buf[pos..end].try_into().ok()?);
            Some((Some(v), end))
        }
        GgufValueType::F64 => {
            let end = pos.checked_add(8)?;
            if end > buf.len() {
                return None;
            }
            Some((None, end))
        }
        GgufValueType::String => {
            let (_s, next) = read_gguf_string(buf, pos)?;
            Some((None, next))
        }
        GgufValueType::Array => {
            let elem_ty = value_type_from_u32(read_u32(buf, pos)?)?;
            let count = read_u64(buf, pos.checked_add(4)?)?;
            let mut cursor = pos.checked_add(12)?;
            for _ in 0..count {
                let (_, next) = read_value(buf, cursor, elem_ty)?;
                cursor = next;
            }
            Some((None, cursor))
        }
    }
}

/// Best-effort extraction of `*.context_length` from a GGUF header. Only
/// invoked as the Entscheidung-9 safety fallback when quantization/size
/// metadata otherwise leaves a `TooBig` decision ambiguous — the caller
/// fetches just the first few KiB via a Range request. Returns `None` on
/// any malformed or truncated input rather than erroring: an unreadable
/// header degrades to `metadataProvenance: unknown`, never blocks the rest
/// of the preview.
pub fn parse_gguf_context_length(buf: &[u8]) -> Option<u64> {
    if buf.len() < 4 || &buf[0..4] != b"GGUF" {
        return None;
    }
    let version = read_u32(buf, 4)?;
    if version < 2 {
        // v1 used 32-bit counts and is long obsolete; not supported.
        return None;
    }
    let _tensor_count = read_u64(buf, 8)?;
    let kv_count = read_u64(buf, 16)?;
    let mut pos = 24usize;
    for _ in 0..kv_count {
        let (key, next) = read_gguf_string(buf, pos)?;
        pos = next;
        let ty = value_type_from_u32(read_u32(buf, pos)?)?;
        pos = pos.checked_add(4)?;
        let (numeric, next) = read_value(buf, pos, ty)?;
        pos = next;
        if key.ends_with(".context_length") {
            if let Some(n) = numeric {
                return Some(n);
            }
        }
    }
    None
}
