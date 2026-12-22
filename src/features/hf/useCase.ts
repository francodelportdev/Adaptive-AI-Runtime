import type { RepoSummary, UseCase } from "./types";

const CODING = /coder|codestral|devstral|starcoder|code/i;
const REASONING = /thinking|reason|qwq|magistral|gpt-oss|(^|[-_/])r1([-_.]|$)/i;
// The largest model the curated list counts as lightweight is 3.8B
const LIGHTWEIGHT_MAX_PARAMETERS = 4e9;

// Hugging Face has no use tag for GGUF repos, so it is guessed from the name and size
export function matchesUse(repo: Pick<RepoSummary, "id" | "parameterCount">, use: UseCase): boolean {
  switch (use) {
    case "coding":
      return CODING.test(repo.id);
    case "reasoning":
      return REASONING.test(repo.id);
    case "lightweight":
      return repo.parameterCount !== null && repo.parameterCount <= LIGHTWEIGHT_MAX_PARAMETERS;
    case "chat":
      return !CODING.test(repo.id);
  }
}
