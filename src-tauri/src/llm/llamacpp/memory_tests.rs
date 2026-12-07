use super::CacheType;
use super::{
    plan, DrafterShape, FreeMemory, Kv, MemoryRefusal, ModelShape, Placement, DEFAULT_CONTEXT,
    TARGET_CONTEXT,
};
use crate::llm::gguf_header::GgufSummary;

#[path = "memory_drafter_tests.rs"]
mod drafter;
#[path = "memory_layer_kinds_tests.rs"]
mod layer_kinds;
#[path = "memory_placement_tests.rs"]
mod placement;

pub(in crate::llm::llamacpp) const GIB: u64 = 1 << 30;

/// A 4B model as the Q4_K_M file of Qwen3: 36 blocks, 8 KV heads of 128, 2.4 GiB.
pub(in crate::llm::llamacpp) fn qwen3_4b() -> ModelShape {
    ModelShape::from_header(
        &GgufSummary {
            architecture: "qwen3".to_owned(),
            block_count: Some(36),
            embedding_length: Some(2560),
            head_count: Some(32),
            head_count_kv: Some(8),
            key_length: Some(128),
            context_length: Some(40960),
            ..Default::default()
        },
        2_400 << 20,
    )
    .unwrap()
}

/// The drafter of Gemma 4 E4B: 94 MiB, a cache of four small layers.
pub(in crate::llm::llamacpp) fn with_drafter(mut shape: ModelShape) -> ModelShape {
    shape.drafter = Some(DrafterShape {
        file_bytes: 94 << 20,
        kv: Kv::dense(16_384),
    });
    shape
}

/// Gemma 4 12B as its file says: 48 blocks, five of six layers look at a window of 1024 tokens with
/// 8 KV heads of 256, the sixth looks at everything with one KV head of 512; trained for 262144.
pub(in crate::llm::llamacpp) fn gemma4_12b() -> ModelShape {
    let heads: Vec<u64> = (0..48)
        .map(|layer| if layer % 6 == 5 { 1 } else { 8 })
        .collect();
    let pattern: Vec<bool> = (0..48).map(|layer| layer % 6 != 5).collect();
    ModelShape::from_header(
        &GgufSummary {
            architecture: "gemma4".to_owned(),
            block_count: Some(48),
            embedding_length: Some(3840),
            head_count: Some(16),
            head_count_kv: None,
            key_length: Some(512),
            context_length: Some(262_144),
            head_count_kv_layers: Some(heads),
            value_length: Some(512),
            key_length_swa: Some(256),
            value_length_swa: Some(256),
            sliding_window: Some(1024),
            sliding_window_pattern: Some(pattern),
            ..Default::default()
        },
        7_120_000_000,
    )
    .unwrap()
}

/// Qwen3.5 4B as its file says: 33 blocks, every fourth one attention (4 KV heads of 256), the others
/// keep a state of 4096 × 128 values; trained for 262144.
pub(in crate::llm::llamacpp) fn qwen35_4b() -> ModelShape {
    ModelShape::from_header(
        &GgufSummary {
            architecture: "qwen35".to_owned(),
            block_count: Some(33),
            head_count: Some(16),
            head_count_kv: Some(4),
            key_length: Some(256),
            context_length: Some(262_144),
            full_attention_interval: Some(4),
            ssm_inner_size: Some(4096),
            ssm_state_size: Some(128),
            ..Default::default()
        },
        3_010_000_000,
    )
    .unwrap()
}
