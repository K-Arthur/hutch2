export async function showApprovalsLoading(outlet) {
  if (!outlet) return;
  const { loadingState } = await import("./approval-inbox-view.js");
  outlet.innerHTML = loadingState();
}
