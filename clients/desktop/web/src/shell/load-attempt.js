// A load that may fail without failing the whole screen. The screen still gets
// a value to render with, and the failure comes back as a message so the screen
// can say what could not be loaded instead of showing empty data.
export async function attempt(request, fallback) {
  try {
    return { value: await request, error: "" };
  } catch (error) {
    return { value: fallback, error: error?.message || String(error) };
  }
}

// { key: result } -> { key: message } for the results that failed.
export function failures(results) {
  return Object.fromEntries(
    Object.entries(results)
      .filter(([, result]) => result.error)
      .map(([key, result]) => [key, result.error]),
  );
}
