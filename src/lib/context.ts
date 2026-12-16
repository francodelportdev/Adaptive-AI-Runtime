const MIN_CONTEXT = 512;

// Powers of two from 512 up to the model max, plus the max and recommended values themselves
export function contextSteps(max: number, recommended: number): number[] {
  const steps = new Set<number>([max, recommended]);
  for (let size = MIN_CONTEXT; size < max; size *= 2) steps.add(size);
  return [...steps].filter((size) => size <= max).sort((a, b) => a - b);
}

// Every other step plus the last, leaving room for the wider recommended label
export function visibleTicks(stepCount: number, recommendedIndex: number): number[] {
  const last = stepCount - 1;
  return Array.from({ length: stepCount }, (_, index) => index).filter(
    (index) =>
      (index === last || index % 2 === 0) &&
      (recommendedIndex < 0 || Math.abs(index - recommendedIndex) > 1),
  );
}
