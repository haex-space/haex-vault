//! Memory estimates for models with window layers and for hybrid models.

use super::*;

#[test]
fn a_model_with_window_layers_is_not_sized_as_if_every_layer_kept_everything() {
    let shape = gemma4_12b();
    // Eight global layers: 1 head × (512 + 512) values × 2 bytes.
    assert_eq!(shape.kv.growing_per_token, 8 * 1024 * 2);
    // Forty window layers: 8 heads × (256 + 256) values × 2 bytes, up to the window and a margin.
    assert_eq!(shape.kv.windowed_per_token, 40 * 8 * 512 * 2);
    assert_eq!(shape.kv.window_tokens, 1024 + 1024);
    // At 128k that is about 2.8 GiB; counting every layer as global with all 16 heads gave 192 GiB.
    let at_128k = shape.kv.bytes(TARGET_CONTEXT);
    assert!(at_128k < 3 * GIB, "{} MiB", at_128k >> 20);
    let every_layer_global = 48 * 16 * 512 * 4 * u64::from(TARGET_CONTEXT);
    assert!(every_layer_global / at_128k > 50);
}

#[test]
fn a_context_shorter_than_the_window_is_counted_whole() {
    let kv = gemma4_12b().kv;
    assert_eq!(
        kv.bytes(512),
        512 * (kv.growing_per_token + kv.windowed_per_token)
    );
}

#[test]
fn a_header_without_a_window_pattern_counts_every_layer_as_growing() {
    let mut shape = gemma4_12b();
    let summary = GgufSummary {
        architecture: "gemma4".to_owned(),
        block_count: Some(48),
        head_count: Some(16),
        head_count_kv: None,
        key_length: Some(512),
        head_count_kv_layers: Some(vec![8; 48]),
        ..Default::default()
    };
    shape.kv = ModelShape::from_header(&summary, 1).unwrap().kv;
    assert_eq!(shape.kv.windowed_per_token, 0);
    assert_eq!(shape.kv.growing_per_token, 48 * 8 * (512 + 512) * 2);
}

#[test]
fn gemma_4_gets_the_target_context_on_a_card_of_12_gib_and_keeps_every_layer_on_it() {
    let free = FreeMemory {
        device: Some(12 * GIB),
        host: 32 * GIB,
    };
    let placed = plan(&gemma4_12b(), free, Some(TARGET_CONTEXT)).unwrap();
    assert_eq!(placed.context, TARGET_CONTEXT);
    assert_eq!(placed.gpu_layers, 49, "all 48 blocks and the output layer");
}

#[test]
fn a_dense_model_still_gives_up_context_before_layers_while_it_stays_above_the_floor() {
    // Qwen3 4B: 147456 bytes per token. 24 GiB hold 2.4 GiB of weights and 128k of cache (18 GiB).
    let roomy = FreeMemory {
        device: Some(24 * GIB),
        host: 32 * GIB,
    };
    let mut shape = qwen3_4b();
    shape.trained_context = Some(262_144);
    assert_eq!(
        plan(&shape, roomy, Some(TARGET_CONTEXT)).unwrap().context,
        TARGET_CONTEXT
    );
    // 8 GiB: 128k and 64k do not fit, 32k (4.5 GiB) does, with every layer on the card.
    let tight = FreeMemory {
        device: Some(8 * GIB),
        host: 32 * GIB,
    };
    let placed = plan(&shape, tight, Some(TARGET_CONTEXT)).unwrap();
    assert_eq!(placed.context, 32_768);
    assert_eq!(placed.gpu_layers, 37);
}

/// With a real file (`HAEX_TEST_GGUF=/path/to/model.gguf cargo test -- --ignored a_real_header`): the
/// header is read as the file has it, and a card of 12 GiB gets the target context, or the file's own limit
/// where that is lower, with every layer on it.
#[test]
#[ignore = "needs a GGUF file"]
fn a_real_header_plans_the_target_context_on_12_gib() {
    let path = std::env::var("HAEX_TEST_GGUF").expect("HAEX_TEST_GGUF");
    let summary = crate::llm::gguf_header::read_summary(&mut std::io::BufReader::new(
        std::fs::File::open(&path).unwrap(),
    ))
    .unwrap();
    let bytes = std::fs::metadata(&path).unwrap().len();
    let shape = ModelShape::from_header(&summary, bytes).unwrap();
    eprintln!(
        "{}: {} layers, trained {:?}, kv {:?}, at {TARGET_CONTEXT}: {} MiB",
        summary.architecture,
        shape.layers,
        shape.trained_context,
        shape.kv,
        shape.kv.bytes(TARGET_CONTEXT) >> 20
    );
    let free = FreeMemory {
        device: Some(12 * GIB),
        host: 32 * GIB,
    };
    let placed = plan(&shape, free, Some(TARGET_CONTEXT)).unwrap();
    eprintln!("12 GiB card: {placed:?}");
    assert_eq!(
        placed.context,
        TARGET_CONTEXT.min(shape.trained_context.unwrap())
    );
    assert_eq!(placed.gpu_layers, shape.layers + 1);
}

#[test]
fn a_hybrid_model_has_a_cache_in_every_fourth_layer_only() {
    let kv = qwen35_4b().kv;
    // Layers 4, 8, ..., 32 are attention layers: 8 × 4 heads × (256 + 256) values × 2 bytes.
    assert_eq!(kv.growing_per_token, 8 * 4 * 512 * 2);
    // The other 25 keep a state of 4096 × 128 × 4 bytes.
    assert_eq!(kv.fixed, 25 * 4096 * 128 * 4);
    assert!(
        kv.bytes(TARGET_CONTEXT) < 5 * GIB,
        "{} MiB",
        kv.bytes(TARGET_CONTEXT) >> 20
    );
}

#[test]
fn a_hybrid_model_gets_the_target_context_on_an_8_gib_card() {
    let free = FreeMemory {
        device: Some(8 * GIB),
        host: 32 * GIB,
    };
    let placed = plan(&qwen35_4b(), free, Some(TARGET_CONTEXT)).unwrap();
    assert_eq!(placed.context, TARGET_CONTEXT);
    assert_eq!(placed.gpu_layers, 34);
}

#[test]
fn a_header_with_more_layers_than_any_model_has_gives_no_shape() {
    let summary = GgufSummary {
        architecture: "qwen3".to_owned(),
        block_count: Some(u64::from(u32::MAX)),
        head_count: Some(8),
        key_length: Some(128),
        ..Default::default()
    };
    assert!(ModelShape::from_header(&summary, 1).is_none());
}
