import test from "node:test";
import assert from "node:assert/strict";
import { renderProviderExperience, providerMatchesFilters } from "../src/shell/views/settings-providers.js";

function overview(overrides = {}) {
  return {
    model_providers: {
      providers: [
        {
          id: "openrouter",
          name: "OpenRouter",
          category: "hosted",
          kind: "openrouter",
          protocol: "openai_chat_completions",
          billing: "pay_as_you_go",
          connected: true,
          notes: "One key, many models.",
          models: [{ id: "deepseek/x" }],
          runtimes: ["hutch_direct"],
          declared_capabilities: ["tools", "streaming"],
          auth_routes: [{ kind: "api_key", label: "API key", status: "supported", billing: "pay_as_you_go" }],
          accounts: [
            {
              id: "default",
              label: "Work",
              credential_ref: "keychain:hutch/openrouter/default",
              key_present: true,
              verified: true,
              selected: true,
            },
          ],
        },
      ],
    },
    media_providers: {
      providers: [
        {
          id: "openai-media",
          name: "OpenAI media",
          categories: ["image", "video", "speech"],
          local: false,
          connection_state: "connected",
          connected: true,
          verification: "read_check",
          api_base: "https://api.openai.com/v1",
          effective_endpoint: "https://api.openai.com/v1",
          endpoint_policy: "fixed_https",
          requires_key: true,
          supported_capabilities: ["image_generation", "video_text_to_video"],
          conditional_capabilities: [],
          unverified_capabilities: ["music_generation"],
          notes: "Images and Sora video.",
          auth_routes: [{ kind: "api_key", label: "OpenAI Platform API key", status: "supported", billing: "pay_as_you_go" }],
          accounts: [
            {
              id: "default",
              label: "Work",
              credential_ref: "keychain:hutch/openai-media/default",
              key_present: true,
              verified: true,
              selected: true,
            },
          ],
        },
        {
          id: "comfyui",
          name: "ComfyUI",
          categories: ["image", "video"],
          local: true,
          connection_state: "unverified",
          connected: false,
          verification: "probe",
          api_base: "http://127.0.0.1:8188",
          effective_endpoint: "http://127.0.0.1:8188",
          configured_endpoint: null,
          endpoint_policy: "custom_endpoint",
          requires_key: false,
          supported_capabilities: [],
          conditional_capabilities: ["image_generation"],
          unverified_capabilities: ["video_understanding"],
          notes: "Local workflow server.",
          auth_routes: [{ kind: "none", label: "Local ComfyUI endpoint", status: "supported", billing: "local" }],
          accounts: [],
        },
      ],
      selection: { schema_version: "1.0.0", image: "openai-media", video: null, speech: null, transcription: null, music: null },
    },
    websearch: {
      config: { schema_version: "1.0.0", provider: "brave", freshness: null, depth: null, max_results: null },
      providers: [
        {
          id: "brave",
          name: "Brave Search API",
          host: "api.search.brave.com",
          auth_header: "X-Subscription-Token: <brave key>",
          credential_ref: "keychain:hutch/brave",
          key_present: true,
          selected: true,
          supports_freshness: true,
          supports_depth: false,
          supports_timestamps: true,
          max_results_limit: 20,
          notes: "Brave Web Search endpoint.",
        },
      ],
    },
    runtimes: {
      runtimes: [
        { id: "hutch_direct", display_name: "Hutch direct API router", available: true, supports_cancellation: true },
        { id: "codex", display_name: "Native Codex execution", available: false, supports_cancellation: true },
      ],
      selection: { default: "hutch_direct", bots: {} },
    },
    generation_jobs: {
      running: 0,
      in_flight: 1,
      jobs: [
        {
          job_id: "gen-1",
          provider: "openai-media",
          operation: "image_generate",
          state: "failed",
          progress: 0,
          error: { code: "provider_auth_failed", message: "OpenAI rejected the credential (401)" },
        },
      ],
    },
    errors: {},
    ...overrides,
  };
}

test("provider directory renders live connection states and capability certainty", () => {
  const html = renderProviderExperience(overview());
  assert.match(html, /data-provider-experience/);
  assert.match(html, /OpenRouter/);
  assert.match(html, /Connected/);
  assert.match(html, /OpenAI media/);
  assert.match(html, /ComfyUI/);
  assert.match(html, /Unverified/);
  assert.match(html, /image_generation/);
  assert.match(html, /image_generation · model\/workflow/);
  assert.match(html, /Not wired: music_generation/);
  assert.match(html, /keychain:hutch\/openai-media\/default/);
  assert.doesNotMatch(html, /sk-[A-Za-z0-9]/);
});

test("provider directory exposes media selection, search privacy, runtimes and failed generation state", () => {
  const html = renderProviderExperience(overview());
  assert.match(html, /data-provider-media-selection/);
  assert.match(html, /data-provider-selection="image"[\s\S]*?openai-media/);
  assert.match(html, /data-provider-search-panel/);
  assert.match(html, /outside Zero Data Retention routing/);
  assert.match(html, /data-provider-runtimes/);
  assert.match(html, /architecture only/);
  assert.match(html, /data-generation-state="failed"/);
  assert.match(html, /provider_auth_failed: OpenAI rejected the credential/);
});

test("provider directory reports offline errors instead of inventing providers", () => {
  const html = renderProviderExperience(
    overview({
      model_providers: null,
      media_providers: null,
      websearch: null,
      runtimes: null,
      generation_jobs: null,
      errors: {
        model_providers: "channel_unavailable: daemon not connected",
        media_providers: "channel_unavailable: daemon not connected",
      },
    }),
  );
  assert.match(html, /data-provider-error="model_providers"/);
  assert.match(html, /channel_unavailable: daemon not connected/);
  assert.match(html, /could not be read from the daemon/);
});

test("provider filters match real rows by category, capability and search text", () => {
  const item = (categories, capabilities, name) => ({
    dataset: { categories, capabilities, name },
  });
  const image = item("image media models", "image_generation tools", "openai media");
  assert.equal(providerMatchesFilters(image, { category: "all", capability: "", search: "" }), true);
  assert.equal(providerMatchesFilters(image, { category: "image", capability: "image_generation", search: "openai" }), true);
  assert.equal(providerMatchesFilters(image, { category: "video", capability: "", search: "" }), false);
  assert.equal(providerMatchesFilters(image, { category: "all", capability: "music_generation", search: "" }), false);
  assert.equal(providerMatchesFilters(image, { category: "all", capability: "", search: "deepgram" }), false);
});
