//! Modular, pure-Rust machine learning flow primitives, embedding pipelines, and vector scoring.
//!
//! Default builds stay fast and dependency-light with a deterministic baseline embedder; enable
//! `--features burn` to integrate full tensor/training flows with the pure-Rust Burn framework.

use app_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Input request for an ML embedding / inference flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MlFlowRequest {
    /// Target model identifier registered in [`ModelRegistry`].
    pub model: String,
    /// Input text corpus to embed or score.
    pub text: String,
}

/// Output produced by an ML flow execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MlFlowResult {
    /// Model used to produce the result.
    pub model: String,
    /// Output embedding vector (unit-normalized).
    pub embedding: Vec<f32>,
    /// Vector dimension.
    pub dimension: usize,
}

/// Pure-Rust embedding model abstraction.
pub trait Embedder: Send + Sync {
    /// Model identifier.
    fn model_name(&self) -> &str;
    /// Output embedding dimension.
    fn dimension(&self) -> usize;
    /// Compute a unit-normalized embedding vector for `input`.
    fn embed(&self, input: &str) -> AppResult<Vec<f32>>;
}

/// Deterministic, dependency-free hash embedder useful for baselines, smoke flows, and CI tests.
#[derive(Debug, Clone)]
pub struct DeterministicHashEmbedder {
    name: String,
    dim: usize,
}

impl DeterministicHashEmbedder {
    /// Create a hash embedder producing `dim`-dimensional unit-normalized vectors.
    #[must_use]
    pub fn new(name: impl Into<String>, dim: usize) -> Self {
        Self {
            name: name.into(),
            dim: dim.max(1),
        }
    }
}

impl Embedder for DeterministicHashEmbedder {
    fn model_name(&self) -> &str {
        &self.name
    }

    fn dimension(&self) -> usize {
        self.dim
    }

    fn embed(&self, input: &str) -> AppResult<Vec<f32>> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation(
                "ml input text cannot be empty".to_string(),
            ));
        }
        let mut vec = vec![0.0_f32; self.dim];
        for token in trimmed.split_whitespace() {
            let hash = fnv1a_64(token.to_ascii_lowercase().as_bytes());
            let idx = (hash as usize) % self.dim;
            let sign = if (hash >> 63) == 0 { 1.0_f32 } else { -1.0_f32 };
            vec[idx] += sign;
        }
        normalize_l2(&mut vec);
        Ok(vec)
    }
}

/// Registry holding named [`Embedder`] implementations for runtime model selection.
#[derive(Default)]
pub struct ModelRegistry {
    models: HashMap<String, Arc<dyn Embedder>>,
}

impl ModelRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
        }
    }

    /// Build a registry pre-loaded with the baseline deterministic embedder.
    #[must_use]
    pub fn with_baseline(model_name: impl Into<String>, dim: usize) -> Self {
        let mut reg = Self::new();
        reg.register(Arc::new(DeterministicHashEmbedder::new(model_name, dim)));
        reg
    }

    /// Register a model implementation.
    pub fn register(&mut self, embedder: Arc<dyn Embedder>) {
        self.models
            .insert(embedder.model_name().to_string(), embedder);
    }

    /// List registered model names in sorted order.
    #[must_use]
    pub fn list_models(&self) -> Vec<String> {
        let mut names: Vec<String> = self.models.keys().cloned().collect();
        names.sort();
        names
    }

    /// Execute an embedding flow using the requested model.
    pub fn run(&self, req: &MlFlowRequest) -> AppResult<MlFlowResult> {
        let model = self.models.get(&req.model).ok_or_else(|| {
            AppError::NotFound(format!("ml model '{}' not registered", req.model))
        })?;
        let embedding = model.embed(&req.text)?;
        Ok(MlFlowResult {
            model: model.model_name().to_string(),
            dimension: embedding.len(),
            embedding,
        })
    }
}

/// Compute cosine similarity between two equal-length vectors.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> AppResult<f32> {
    if a.len() != b.len() {
        return Err(AppError::Ml(format!(
            "vector dimension mismatch: {} vs {}",
            a.len(),
            b.len()
        )));
    }
    let mut dot = 0.0_f32;
    let mut norm_a = 0.0_f32;
    let mut norm_b = 0.0_f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom <= f32::EPSILON {
        return Ok(0.0);
    }
    Ok(dot / denom)
}

fn normalize_l2(vec: &mut [f32]) {
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > f32::EPSILON {
        for v in vec.iter_mut() {
            *v /= norm;
        }
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Pure-Rust Burn (`NdArray` backend) tensor-backed embedder enabled with `--features burn`.
#[cfg(feature = "burn")]
#[derive(Debug, Clone)]
pub struct BurnLinearEmbedder {
    name: String,
    dim: usize,
}

#[cfg(feature = "burn")]
impl BurnLinearEmbedder {
    /// Construct a Burn tensor-backed embedder producing `dim`-dimensional unit vectors.
    #[must_use]
    pub fn new(name: impl Into<String>, dim: usize) -> Self {
        Self {
            name: name.into(),
            dim: dim.max(1),
        }
    }
}

#[cfg(feature = "burn")]
impl Embedder for BurnLinearEmbedder {
    fn model_name(&self) -> &str {
        &self.name
    }

    fn dimension(&self) -> usize {
        self.dim
    }

    fn embed(&self, input: &str) -> AppResult<Vec<f32>> {
        use burn::tensor::{Device, Tensor};

        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation(
                "ml input text cannot be empty".to_string(),
            ));
        }

        let mut features = vec![0.0_f32; self.dim];
        for token in trimmed.split_whitespace() {
            let h = fnv1a_64(token.to_ascii_lowercase().as_bytes());
            let idx = (h as usize) % self.dim;
            features[idx] += if (h >> 63) == 0 { 1.0 } else { -1.0 };
        }

        let device = Device::default();
        let t = Tensor::<1>::from_floats(features.as_slice(), &device);
        let norm: f32 = t.clone().powf_scalar(2.0).sum().sqrt().into_scalar();
        let normalized = if norm > f32::EPSILON {
            t.div_scalar(norm)
        } else {
            t
        };
        let data = normalized.into_data();
        data.try_to_vec::<f32>()
            .map_err(|e| AppError::Ml(format!("burn tensor conversion failed: {e:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "burn")]
    #[test]
    fn burn_linear_embedder_produces_normalized_vector() {
        let embedder = BurnLinearEmbedder::new("burn-ndarray-v1", 16);
        let v = embedder
            .embed("rust burn tensor embedding")
            .expect("burn embed succeeds");
        assert_eq!(v.len(), 16);
        let sim = cosine_similarity(&v, &v).expect("cosine ok");
        assert!((sim - 1.0).abs() < 1e-4);
    }

    #[test]
    fn baseline_embedder_is_deterministic_and_normalized() {
        let reg = ModelRegistry::with_baseline("baseline-embed-v1", 16);
        let req = MlFlowRequest {
            model: "baseline-embed-v1".to_string(),
            text: "rust docker vector database".to_string(),
        };
        let a = reg.run(&req).expect("first run");
        let b = reg.run(&req).expect("second run");
        assert_eq!(a.embedding, b.embedding);
        assert_eq!(a.dimension, 16);
        let sim = cosine_similarity(&a.embedding, &b.embedding).expect("cosine");
        assert!((sim - 1.0).abs() < 1e-5);
    }

    #[test]
    fn rejects_empty_input_and_unknown_model() {
        let reg = ModelRegistry::with_baseline("baseline-embed-v1", 8);
        assert!(
            reg.run(&MlFlowRequest {
                model: "missing".into(),
                text: "hello".into()
            })
            .is_err()
        );
        assert!(
            reg.run(&MlFlowRequest {
                model: "baseline-embed-v1".into(),
                text: "   ".into()
            })
            .is_err()
        );
    }
}
