// Mobile defaults directly to Chat UI without asking users to pick between Chat UI and TUI.
export async function shouldPresentSessionViewOptIn(): Promise<boolean> {
  return false
}
