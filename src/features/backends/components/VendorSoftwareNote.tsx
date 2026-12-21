import { useTranslation } from "react-i18next";

const VENDOR_BACKENDS = ["rocm", "sycl", "openvino", "opencl"] as const;

export function VendorSoftwareNote({ variant }: { variant: string }) {
  const { t } = useTranslation();
  const backend = VENDOR_BACKENDS.find((name) => variant.split("-")[0] === name);
  return backend ? <p className="text-xs text-tight">{t(`backends.vendorSoftware.${backend}`)}</p> : null;
}
