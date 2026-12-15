export const PERMISSIONS_INTRO =
  "Hutch sorts permissions into four tiers. They are enforced at run time. A permission profile can only narrow what the policy allows; it can never widen it.";

export const PERMISSION_TIERS = [
  {
    id: "reads_freely",
    term: "Reads freely",
    detail:
      "A read-only action in the profile’s scope needs no approval. It still cannot cross a policy deny.",
  },
  {
    id: "writes_with_approval",
    term: "Writes with approval",
    detail:
      "A write parks for your decision unless a scoped standing rule already covers that class.",
  },
  {
    id: "always_parked",
    term: "Always parked",
    detail:
      "The action parks every time, even if an allowlist would allow it.",
  },
  {
    id: "never_allowed",
    term: "Never allowed",
    detail:
      "The action is denied outright. No approval and no rule can authorise it.",
  },
];

export const BARRED_CLASSES = ["pay", "sign", "delete"];

export const BARRED_STATEMENT =
  "Some classes never become a standing rule: pay, sign, delete, and any new send. A single action can still be approved. The class cannot be waved through.";

export const THREAD_REPLY_STATEMENT =
  "The one narrow exception is a reply inside a thread you have already sent in or approved a send in, to the same recipients only, with no attachment. It is still receipted and counted, and every such send still has to pass the intent checker. That checker is not built yet, so today these replies still park. If the recipients change or an attachment appears, the action parks as a new send.";

export const INTENT_CHECKER_STATEMENT =
  "The intent checker is not built. The thread-reply exception above is designed but not cleared by it, so those sends still park.";

export const BATCHING_STATEMENT =
  "Low-risk parked items can be batched instead of interrupting. Each one keeps its full card one tap away.";
