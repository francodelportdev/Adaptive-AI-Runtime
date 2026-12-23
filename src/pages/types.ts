export const PAGE_IDS = ["dashboard", "models", "hardware", "chat", "settings"] as const;
export type PageId = (typeof PAGE_IDS)[number];

export const SETTINGS_SECTIONS = ["general", "backends", "localApi", "huggingFace", "about"] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export type ModelsTab = "library" | "discover";

// A page, optionally opened at one of its sections
export type NavTarget =
  | { page: Exclude<PageId, "settings" | "models"> }
  | { page: "settings"; section?: SettingsSection }
  | { page: "models"; tab?: ModelsTab; repo?: string; model?: string };
