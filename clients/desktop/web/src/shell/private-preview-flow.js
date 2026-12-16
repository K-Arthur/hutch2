export async function fetchOptions(api) {
  try {
    const result = await api.privateModelOptions();
    if (result?.available === false) {
      return {
        options: result,
        error: result.reason || "The provider list could not be read.",
      };
    }
    return { options: result || { available: true, providers: [] }, error: "" };
  } catch (error) {
    return {
      options: { available: false, providers: [] },
      error: error?.message || String(error),
    };
  }
}

export async function fetchPreview(api, provider, model) {
  try {
    const result = await api.privateModelPreview({
      botId: "hutch",
      provider: provider || null,
      model: model || null,
    });
    if (result?.ok) return { ok: true, preview: result.preview };
    return {
      ok: false,
      error: result?.error || {
        code: "preview_failed",
        message: "The daemon returned no private model preview.",
      },
    };
  } catch (error) {
    return {
      ok: false,
      error: { code: "channel_unavailable", message: error?.message || String(error) },
    };
  }
}
