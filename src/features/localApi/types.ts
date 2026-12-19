export interface LocalApiSettings {
  enabled: boolean;
  port: number;
  apiKey: string | null;
}

export const LOCAL_API_ERROR_KINDS = [
  "apiKeyRequired",
  "invalidOrigin",
  "portInUse",
  "bind",
  "locked",
  "runtime",
  "settings",
  "keyring",
] as const;
export type LocalApiErrorKind = (typeof LOCAL_API_ERROR_KINDS)[number];

export interface LocalApiError {
  kind: LocalApiErrorKind | "unknown";
  message: string | null;
}

export interface LocalApiStatus {
  settings: LocalApiSettings;
  // Set while the server listens
  baseUrl: string | null;
  error: LocalApiError | null;
}
