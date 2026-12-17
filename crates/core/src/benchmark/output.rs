use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkResult {
    pub threads: usize,
    pub gpu_layers: u64,
    pub prompt_tokens_per_second: f64,
    pub generation_tokens_per_second: f64,
}

#[derive(Debug, Deserialize)]
struct Row {
    n_threads: usize,
    n_gpu_layers: i64,
    n_prompt: u64,
    n_gen: u64,
    samples_ts: Vec<f64>,
}

impl Row {
    // Other programs can only slow a sample down, so the fastest one is the least disturbed
    fn speed(&self) -> f64 {
        self.samples_ts.iter().copied().fold(0.0, f64::max)
    }
}

// llama-bench prints prompt and generation as separate rows
pub fn parse_results(json: &str) -> Result<Vec<BenchmarkResult>, serde_json::Error> {
    let rows: Vec<Row> = serde_json::from_str(json)?;
    let mut results: Vec<BenchmarkResult> = Vec::new();
    for row in &rows {
        let index = results
            .iter()
            .position(|r| r.threads == row.n_threads)
            .unwrap_or_else(|| {
                results.push(BenchmarkResult {
                    threads: row.n_threads,
                    gpu_layers: u64::try_from(row.n_gpu_layers).unwrap_or(0),
                    prompt_tokens_per_second: 0.0,
                    generation_tokens_per_second: 0.0,
                });
                results.len() - 1
            });
        match (row.n_prompt, row.n_gen) {
            (_, 0) => results[index].prompt_tokens_per_second = row.speed(),
            (0, _) => results[index].generation_tokens_per_second = row.speed(),
            _ => {}
        }
    }
    Ok(results)
}

pub fn fastest(results: &[BenchmarkResult]) -> Option<&BenchmarkResult> {
    results.iter().max_by(|a, b| {
        a.generation_tokens_per_second
            .total_cmp(&b.generation_tokens_per_second)
    })
}

// "llama-bench: benchmark 2/4: generation run 1/2" means 1 run of 2 per benchmark just started
pub fn parse_progress(line: &str) -> Option<(u32, u32)> {
    let (_, rest) = line.split_once("benchmark ")?;
    let (benchmark, rest) = rest.split_once(": ")?;
    let (_, run) = rest.split_once(" run ")?;
    let (benchmark, benchmarks) = parse_fraction(benchmark)?;
    let (run, runs) = parse_fraction(run)?;
    let completed = (benchmark.checked_sub(1)?)
        .checked_mul(runs)?
        .checked_add(run.checked_sub(1)?)?;
    Some((completed, benchmarks.checked_mul(runs)?))
}

fn parse_fraction(text: &str) -> Option<(u32, u32)> {
    let (part, total) = text.trim().split_once('/')?;
    Some((part.parse().ok()?, total.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_OUTPUT: &str = include_str!("fixtures/llama-bench-b13368.json");

    #[test]
    fn parses_real_output() {
        let results = parse_results(REAL_OUTPUT).expect("json");
        assert_eq!(
            results,
            [
                BenchmarkResult {
                    threads: 2,
                    gpu_layers: 0,
                    prompt_tokens_per_second: 14.0668,
                    generation_tokens_per_second: 6.14095,
                },
                BenchmarkResult {
                    threads: 4,
                    gpu_layers: 0,
                    prompt_tokens_per_second: 14.8921,
                    generation_tokens_per_second: 6.19748,
                },
            ]
        );
    }

    #[test]
    fn one_disturbed_sample_does_not_decide() {
        // By average, 4 threads would lose because of one sample at 2.8 t/s
        let results = parse_results(REAL_OUTPUT).expect("json");
        assert_eq!(fastest(&results).map(|r| r.threads), Some(4));
    }

    #[test]
    fn rejects_truncated_output() {
        assert!(parse_results("[").is_err());
        assert!(parse_results("").is_err());
        assert!(fastest(&[]).is_none());
    }

    #[test]
    fn reads_progress_lines() {
        let parse = |text: &str| parse_progress(&format!("llama-bench: benchmark {text}"));
        assert_eq!(parse("1/4: prompt run 1/2"), Some((0, 8)));
        assert_eq!(parse("4/4: generation run 2/2"), Some((7, 8)));
        assert_eq!(parse("2/4: warmup generation run"), None);
        assert_eq!(parse("1/4: starting"), None);
        assert_eq!(parse("0/4: prompt run 0/2"), None);
        assert_eq!(parse_progress("load_backend: loaded CPU backend"), None);
    }
}
