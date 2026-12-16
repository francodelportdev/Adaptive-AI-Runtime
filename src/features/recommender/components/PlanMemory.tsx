import { useTranslation } from "react-i18next";
import { MemoryBar } from "../../../components/MemoryBar";
import { useFormatters } from "../../hardware/useFormatters";
import type { Plan } from "../types";

interface PlanMemoryBarProps {
  title: string;
  budgetBytes: number;
  usage: { weightsBytes: number; kvBytes: number; overheadBytes: number };
  afterClosingApps?: boolean;
  availableNowBytes?: number;
}

export function PlanMemory({ plan }: { plan: Plan }) {
  const { t } = useTranslation();
  const { ram, vram } = plan.memory;
  // Plans beyond the current budget are judged against the "close other apps" budget
  const usesClosedBudget =
    plan.requiresClosingApps || plan.status === "exceedsRam" || plan.status === "doesNotFit";

  return (
    <>
      <PlanMemoryBar
        title={t("recommendation.memory.ram")}
        budgetBytes={usesClosedBudget ? ram.budgetIfClosedBytes : ram.budgetBytes}
        usage={ram}
        afterClosingApps={usesClosedBudget}
        availableNowBytes={usesClosedBudget ? ram.budgetBytes : undefined}
      />
      {vram && (
        <PlanMemoryBar title={t("recommendation.memory.vram")} budgetBytes={vram.budgetBytes} usage={vram} />
      )}
    </>
  );
}

function PlanMemoryBar({
  title,
  budgetBytes,
  usage,
  afterClosingApps = false,
  availableNowBytes,
}: PlanMemoryBarProps) {
  const { t } = useTranslation();
  const format = useFormatters();
  const used = usage.weightsBytes + usage.kvBytes + usage.overheadBytes;
  const over = used > budgetBytes;
  const remainder = format.bytes(Math.abs(budgetBytes - used));
  const label = (id: "weights" | "kv" | "overhead", bytes: number) =>
    `${t(`recommendation.memory.${id}`)} ${format.bytes(bytes)}`;

  return (
    <MemoryBar
      title={title}
      used={format.bytes(used)}
      caption={t(afterClosingApps ? "recommendation.memory.ofBudgetClosingApps" : "recommendation.memory.ofBudget", {
        budget: format.bytes(budgetBytes),
      })}
      budgetBytes={budgetBytes}
      segments={[
        {
          id: "weights",
          label: label("weights", usage.weightsBytes),
          bytes: usage.weightsBytes,
          className: "bg-weights",
        },
        { id: "kv", label: label("kv", usage.kvBytes), bytes: usage.kvBytes, className: "bg-kv-cache" },
        {
          id: "overhead",
          label: label("overhead", usage.overheadBytes),
          bytes: usage.overheadBytes,
          className: "bg-overhead",
        },
      ]}
      remainder={{
        label: t(over ? "recommendation.memory.over" : "recommendation.memory.free", { value: remainder }),
        over,
      }}
      marker={
        availableNowBytes === undefined
          ? undefined
          : {
              bytes: availableNowBytes,
              label: t("recommendation.memory.availableNow", { value: format.bytes(availableNowBytes) }),
            }
      }
    />
  );
}
