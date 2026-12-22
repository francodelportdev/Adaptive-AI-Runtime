const STORAGE_KEY = "firstChatDone";

// Set after the first complete reply, for the getting started checklist
export function markFirstChat() {
  localStorage.setItem(STORAGE_KEY, "true");
}

export function hasChatted(): boolean {
  return localStorage.getItem(STORAGE_KEY) === "true";
}
