import { useEffect, useSyncExternalStore } from "react";
import { invokeCommand } from "../../lib/tauri";
import { useBackends } from "../backends/BackendsProvider";
import { useBenchmark } from "../benchmark/BenchmarkProvider";
import { toHfError } from "./errors";
import type { QuickPlan } from "./types";

// Each request reads up to this many headers; the rest wait for the next one
const BATCH_SIZE = 8;
// Lets the repos that scroll into view together share a request
const BATCH_DELAY_MS = 80;

const cache = new Map<string, QuickPlan>();
const queued = new Set<string>();
const inFlight = new Set<string>();
const listeners = new Set<() => void>();
let generation = "";
let timer: ReturnType<typeof setTimeout> | null = null;
let version = 0;

function notify() {
  version += 1;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function flush() {
  timer = null;
  const batch = [...queued].slice(0, BATCH_SIZE);
  if (batch.length === 0) return;
  for (const repo of batch) {
    queued.delete(repo);
    inFlight.add(repo);
  }
  const started = generation;
  const store = (plans: QuickPlan[]) => {
    for (const repo of batch) inFlight.delete(repo);
    if (started === generation) for (const plan of plans) cache.set(plan.repo, plan);
    notify();
    if (queued.size > 0) schedule();
  };
  invokeCommand("hf_quick_plans", { repos: batch }).then(store, (err: unknown) => {
    const error = toHfError(err);
    store(batch.map((repo) => ({ repo, quant: null, sizeBytes: null, plan: null, error })));
  });
}

function schedule() {
  timer ??= setTimeout(flush, BATCH_DELAY_MS);
}

function request(repo: string) {
  if (cache.has(repo) || queued.has(repo) || inFlight.has(repo)) return;
  queued.add(repo);
  schedule();
}

// Plans change with every measurement and backend switch, so they start over
function useGeneration() {
  const { measurements } = useBenchmark();
  const { registry } = useBackends();
  const next = `${measurements}|${registry.active ?? ""}`;
  if (next !== generation) {
    generation = next;
    cache.clear();
    queued.clear();
  }
}

// The cached plan of a repo, asked for once `enabled` turns true
export function useQuickPlan(repo: string, enabled: boolean): QuickPlan | null {
  useGeneration();
  useSyncExternalStore(subscribe, () => version);
  useEffect(() => {
    if (enabled) request(repo);
  }, [repo, enabled]);
  return cache.get(repo) ?? null;
}

// Several repos at once, e.g. for a filter over a whole list
export function useQuickPlanMap(): ReadonlyMap<string, QuickPlan> {
  useGeneration();
  useSyncExternalStore(subscribe, () => version);
  return cache;
}

export function fits(plan: QuickPlan): boolean {
  return plan.plan?.status === "comfortable" || plan.plan?.status === "tight";
}
