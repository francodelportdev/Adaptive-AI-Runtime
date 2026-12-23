mod analysis;
mod client;
mod curated;
mod download;
mod error;
mod plans;
mod quants;
mod range;
#[cfg(test)]
mod test_server;

pub use analysis::{AnalysisCache, RemoteModel, analyze_remote};
pub use client::{
    Gate, HF_URL, HfClient, RepoFile, RepoInfo, RepoSummary, SearchFilters, SearchSort,
};
pub use curated::{
    CuratedModel, CuratedPick, QuickPlan, UseCase, curated, is_moe, pick_for_machine,
    representative_quant,
};
pub use download::{
    DISK_RESERVE, DownloadPhase, DownloadPlan, DownloadProgress, PartialDownload, Reconnect,
    RetryPolicy, discard, download, download_id, list_partials, partial_plan, repo_dir_name,
};
pub use error::HfError;
pub use plans::{
    BALANCED_CEILING, Comparison, MIN_SPEED_SHARE, MIN_USEFUL_CONTEXT, QuantPlan, QuantPriority,
    Recommendation, Recommendations, RepoPlans, Rule, SMALL_MODEL_PARAMETERS, Tradeoff,
    balanced_floor, fits, plan_quants, recommend_all,
};
pub use quants::{QualityTier, QuantFiles, group_quants, quality_rank, quality_tier, quant_name};
pub use range::{MAX_HEADER_BYTES, RangeReader};
