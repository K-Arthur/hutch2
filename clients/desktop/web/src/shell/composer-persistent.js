import { modelSupportsPersistent } from "./composer-popovers.js";

export async function saveModelSelection({
  api,
  bot,
  ui,
  modelCatalog,
  modelId,
  providerId,
}) {
  const capable = modelSupportsPersistent(modelCatalog, providerId, modelId);
  if (!capable) ui.persistent = false;
  await api.botUpdate(bot.id, {
    model: {
      sticky: true,
      provider: providerId || null,
      model: modelId,
      persistent: Boolean(ui.persistent === true),
    },
  });
  ui.modelOverride = modelId;
  ui.providerOverride = providerId;
  return capable;
}

export async function savePersistentSelection({
  api,
  bot,
  ui,
  modelCatalog,
  next,
}) {
  if (
    next &&
    !modelSupportsPersistent(modelCatalog, ui.providerOverride || "", ui.modelOverride || "")
  ) {
    return { error: "This model does not support Persistent mode." };
  }
  if (!ui.modelOverride) {
    return { error: "Choose a model first to set its execution mode.", close: true };
  }
  ui.persistent = next;
  await api.botUpdate(bot.id, {
    model: {
      sticky: true,
      provider: ui.providerOverride || null,
      model: ui.modelOverride,
      persistent: next,
    },
  });
  return { ok: true };
}
