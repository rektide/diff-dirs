use crate::Result;
use diff_dirs_perf_fixture::{canonical, sha256};
use diff_dirs_tree_inspect::{
    ComparisonRecipe, ContentCheck, LayoutCheck, SampleBytes, SemanticId, StatChecks,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum StatPredicate {
    Size,
    SizeMtime,
    SizeMtimeMode,
}
impl StatPredicate {
    pub fn checks(self) -> StatChecks {
        match self {
            Self::Size => "size",
            Self::SizeMtime => "size,mtime",
            Self::SizeMtimeMode => "size,mtime,mode",
        }
        .parse()
        .expect("fixed stat selection")
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "method", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HashMethod {
    Full,
    Sampled { bytes: u64 },
    Exact,
}

/// Algorithms/seeds/profile/SYNC are fixed by the production semantic identity.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub stat: Option<StatPredicate>,
    pub layout: Option<HashMethod>,
    pub content: Option<HashMethod>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub family: String,
    pub version: u32,
    pub parameters: Vec<u8>,
}
impl From<SemanticId> for Identity {
    fn from(id: SemanticId) -> Self {
        Self {
            family: id.family,
            version: id.version,
            parameters: id.parameters,
        }
    }
}
impl Recipe {
    pub fn alias(name: &str) -> Result<Self> {
        let mut r = Self {
            stat: None,
            layout: None,
            content: None,
        };
        match name {
            "stat" | "stat-size-mtime" => r.stat = Some(StatPredicate::SizeMtime),
            "stat-size" => r.stat = Some(StatPredicate::Size),
            "stat-mode" => r.stat = Some(StatPredicate::SizeMtimeMode),
            "content-full" => r.content = Some(HashMethod::Full),
            "content-sampled-16k" => r.content = Some(HashMethod::Sampled { bytes: 16384 }),
            "content-sampled-32k" => r.content = Some(HashMethod::Sampled { bytes: 32768 }),
            "content-exact" => r.content = Some(HashMethod::Exact),
            "layout-full" => r.layout = Some(HashMethod::Full),
            "layout-sampled-16k" => r.layout = Some(HashMethod::Sampled { bytes: 16384 }),
            "layout-sampled-32k" => r.layout = Some(HashMethod::Sampled { bytes: 32768 }),
            "layout-direct" => r.layout = Some(HashMethod::Exact),
            _ => {
                return Err(format!(
                    "unknown recipe alias: {name}; use an explicit descriptor for compounds"
                )
                .into());
            }
        }
        Ok(r)
    }
    pub fn core(&self) -> Result<ComparisonRecipe> {
        let mut r = if let Some(stat) = self.stat {
            ComparisonRecipe::stat(stat.checks())
        } else if self.layout.is_some() {
            ComparisonRecipe::layout_hash()
        } else if self.content.is_some() {
            ComparisonRecipe::content_hash()
        } else {
            return Err("empty comparison recipe".into());
        };
        if let Some(method) = self.layout {
            r = r.with_layout(match method {
                HashMethod::Full => LayoutCheck::FullHash,
                HashMethod::Exact => LayoutCheck::Direct,
                HashMethod::Sampled { bytes } => LayoutCheck::SampledHash(SampleBytes::new(bytes)?),
            });
        }
        if let Some(method) = self.content {
            r = r.with_content(match method {
                HashMethod::Full => ContentCheck::FullHash,
                HashMethod::Exact => ContentCheck::ExactBytes,
                HashMethod::Sampled { bytes } => {
                    ContentCheck::SampledHash(SampleBytes::new(bytes)?)
                }
            });
        }
        Ok(r)
    }
    pub fn identity(&self) -> Result<Identity> {
        Ok(self.core()?.identity().into())
    }
    pub fn id(&self) -> Result<String> {
        Ok(sha256(&canonical(&self.identity()?)?))
    }
    /// Same target predicate, not the same algorithm or collision guarantee.
    pub fn predicate(&self) -> String {
        format!(
            "stat={:?};layout={};content={};links=literal;namespace=paired-with-opaque-roots/v1",
            self.stat,
            self.layout.is_some(),
            self.content.is_some()
        )
    }
    pub fn guarantee(&self) -> &'static str {
        if [self.layout, self.content]
            .into_iter()
            .flatten()
            .any(|m| m != HashMethod::Exact)
        {
            "probabilistic-xxhash-noncryptographic"
        } else if self.layout.is_some() || self.content.is_some() {
            "exact-under-quiescence-and-observation-profile"
        } else {
            "metadata-heuristic-not-byte-equality"
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RecipeInput {
    Alias(String),
    Explicit(Recipe),
}
impl RecipeInput {
    pub fn resolve(&self) -> Result<Recipe> {
        let r = match self {
            Self::Alias(s) => Recipe::alias(s)?,
            Self::Explicit(r) => r.clone(),
        };
        r.core()?;
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_versioned_identities_and_predicates() {
        let a = Recipe::alias("content-full").unwrap();
        let b = Recipe::alias("content-sampled-16k").unwrap();
        assert_eq!(a.predicate(), b.predicate());
        assert_ne!(a.id().unwrap(), b.id().unwrap());
        assert_ne!(a.predicate(), Recipe::alias("stat").unwrap().predicate());
        assert!(
            serde_json::from_str::<Recipe>(
                r#"{"stat":null,"layout":null,"content":{"method":"sampled","bytes":1,"extra":1}}"#
            )
            .is_err()
        );
        assert!(
            Recipe {
                stat: None,
                layout: None,
                content: Some(HashMethod::Sampled { bytes: 0 })
            }
            .core()
            .is_err()
        );
        assert!(Recipe::alias("invented").is_err());
    }
}
