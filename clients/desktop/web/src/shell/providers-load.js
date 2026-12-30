import { attempt } from "./load-attempt.js";

/** Load the provider directory through the desktop bridge; never invents providers. */
export async function loadProviderOverview(api) {
  if (typeof api.providersOverview !== "function") {
    return { value: null, error: "Provider directory bridge is unavailable." };
  }
  return attempt(api.providersOverview(), {});
}
