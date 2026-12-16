export const PAGE_IDS = ["dashboard", "models", "hardware", "chat", "settings"] as const;
export type PageId = (typeof PAGE_IDS)[number];
