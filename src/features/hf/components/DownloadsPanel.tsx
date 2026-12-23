import { useTranslation } from "react-i18next";
import { Card } from "../../../components/Card";
import { DownloadList } from "../../downloads/components/DownloadList";
import { useDownloads } from "../DownloadsProvider";

// The same list as the sidebar's panel, next to where downloads start. Hidden when empty
export function DownloadsPanel() {
  const { t } = useTranslation();
  const { active, partials, failure } = useDownloads();
  if (!active && partials.length === 0 && !failure) return null;
  return (
    <Card title={t("downloads.title")}>
      <DownloadList />
    </Card>
  );
}
