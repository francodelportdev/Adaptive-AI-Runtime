import { Trash2 } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Alert } from "../../../components/Alert";
import { formatBytes } from "../../../lib/format";
import { useRuntime } from "../../runtime/RuntimeProvider";
import type { LibraryErrorInfo, ModelEntry } from "../types";
import type { Library } from "../useLibrary";
import { DeleteModelDialog } from "./DeleteModelDialog";
import { ModelSummary } from "./ModelSummary";

interface LibraryListProps {
  library: Library;
  selectedPath: string | null;
  disabled: boolean;
  onSelect: (model: ModelEntry) => void;
  onRemoved: (model: ModelEntry) => void;
}

// Shown until the header is read, or when it has no name
function fileName(model: ModelEntry): string {
  const file = model.path.split(/[\\/]/).pop() ?? model.id;
  return file.replace(/\.gguf$/i, "");
}

export function LibraryList({ library, selectedPath, disabled, onSelect, onRemoved }: LibraryListProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const { status } = useRuntime();
  const [removing, setRemoving] = useState<ModelEntry | null>(null);
  const [error, setError] = useState<LibraryErrorInfo | null>(null);
  const { models, overviews, remove } = library;
  if (models.length === 0 && !error) return null;

  const nameOf = (model: ModelEntry) => overviews?.get(model.id)?.name ?? fileName(model);
  // Rust checks all of this again
  const blocked = (model: ModelEntry) => {
    if (status.state !== "stopped" && status.state !== "error" && status.model?.path === model.path) {
      return t("models.delete.loaded");
    }
    return model.source === "library" && model.origin === null ? t("models.delete.notDownloaded") : null;
  };

  const confirm = async (model: ModelEntry) => {
    setError(null);
    const failure = await remove(model.id);
    setRemoving(null);
    if (failure) setError(failure);
    else onRemoved(model);
  };

  return (
    <>
      {error && <Alert message={t(`models.delete.errors.${error.kind}`)} detail={error.message} />}
      <ul className="flex flex-col gap-1.5" aria-label={t("models.library")}>
        {models.map((model) => {
          const selected = model.path === selectedPath;
          const overview = overviews?.get(model.id);
          const name = nameOf(model);
          const reason = blocked(model);
          const deleteLabel = t(model.source === "external" ? "models.delete.removeName" : "models.delete.deleteName", {
            name,
          });
          return (
            <li
              key={model.id}
              className={`flex items-start rounded-tile border transition-colors ${
                selected ? "border-accent bg-active" : "border-border bg-panel hover:bg-active"
              }`}
            >
              <button
                type="button"
                disabled={disabled}
                aria-current={selected}
                onClick={() => onSelect(model)}
                className="min-w-0 flex-1 rounded-tile py-2.5 pl-3 text-left disabled:cursor-not-allowed"
              >
                <ModelSummary
                  name={name}
                  quantization={model.origin?.quant ?? overview?.quantization ?? null}
                  details={[
                    model.sizeBytes === null ? t("models.missing") : formatBytes(model.sizeBytes, locale),
                    t(`models.source.${model.origin ? "downloaded" : model.source}`),
                  ]}
                  plan={overview?.plan ?? null}
                  note={overviews === null ? t("models.planLoading") : t("models.planUnavailable")}
                />
              </button>
              <button
                type="button"
                aria-label={deleteLabel}
                title={reason ?? deleteLabel}
                disabled={disabled || reason !== null}
                onClick={() => setRemoving(model)}
                className="m-1.5 shrink-0 rounded-control p-1.5 text-muted transition-colors hover:bg-danger/10 hover:text-danger disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent disabled:hover:text-muted"
              >
                <Trash2 aria-hidden="true" className="size-3.5" />
              </button>
            </li>
          );
        })}
      </ul>
      {removing && (
        <DeleteModelDialog
          model={removing}
          name={nameOf(removing)}
          onConfirm={() => confirm(removing)}
          onCancel={() => setRemoving(null)}
        />
      )}
    </>
  );
}
