pub(super) fn help_text() -> &'static str {
    "hutch-daemon provider <command>

Commands:
  fetch --provider ID [--kind KIND] [--display-name NAME] [--api-base URL]
        [--auth-method api_key|oauth|none] [--credential-ref REF]
        [--region REGION] [--organization ID] [--project ID]
        [--api-version VERSION] [--header NAME=VALUE ...]
        [--model ID=TIER ...] [--sort price|throughput|latency] [--json]
      Fetch live model metadata from the provider models API, then write the
      C4 provider record to <app-data>/providers/ID.json. No context length or
      price is ever taken from a configuration literal.
  validate [--app-data PATH]
      Validate every provider record and router.json, printing the live model
      metadata and difficulty rules.
  limits [--app-data PATH] [--json]
      Print per-bot provisioning key identities and provider-side limits, plus
      the ZDR declaration and its stated limit. Secrets are never read or shown.
  route --prompt TEXT [--bot ID] [--difficulty trivial|standard|hard]
        [--system TEXT] [--memory TEXT] [--skills TEXT] [--context TEXT ...]
        [--needs-tools] [--needs-structured-outputs] [--min-context N]
        [--modality text|image|audio|video] [--background] [--zdr]
        [--variant floor|nitro|exacto|free] [--max-tokens N]
      Resolve the routing decision and print it without making a provider call.
  run --prompt TEXT [same flags as route] [--json]
      Assemble the stable prefix (system, memory, skills) with volatile content
      last, route, call the provider once, and write run.started, the routing
      decision, a Hutch-computed budget.tick, the prompt cache measurement and
      run.ended to the transcript.
  provision-key --provider ID --bot ID --limit USD --management-key-ref REF
                [--hutch-cap USD] [--app-data PATH]
      Create one OpenRouter provisioning key for the bot, store its secret in
      the OS keychain, and record only key_ref plus the provider-side limit."
}
