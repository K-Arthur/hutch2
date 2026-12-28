export const STEP_LABELS = [
  { step: 1, label: "Provider" },
  { step: 2, label: "Workspace" },
  { step: 3, label: "Permissions" },
  { step: 4, label: "Practice approval" },
  { step: 5, label: "First run" },
];

export function resolveStep(status, current) {
  if (current && current >= 1 && current <= 5) return current;
  if (status?.state === "complete") return 5;
  if (status?.practice_decision) return 5;
  if (status?.connected && status?.workspace) return 4;
  if (status?.connected) return 2;
  return 1;
}

export function stepState(index, step) {
  if (index < step) return "done";
  if (index === step) return "current";
  return "todo";
}

export function providerById(options, id) {
  return (options?.providers || []).find((provider) => provider.id === id) || options?.providers?.[0] || null;
}

export function providerModel(options, id) {
  return providerById(options, id)?.default_model || "";
}

export function formatUsd(value) {
  if (value === null || value === undefined || Number.isNaN(Number(value))) return "unknown";
  const number = Number(value);
  if (number === 0) return "$0.00";
  if (number < 0.01) return `$${number.toFixed(6)}`;
  return `$${number.toFixed(4)}`;
}

export function practiceDecided(status) {
  return Boolean(status?.practice_decision);
}

export function activeStepDone(step, status) {
  switch (step) {
    case 1:
      return Boolean(status?.connected);
    case 2:
      return Boolean(status?.workspace);
    case 3:
      return Boolean(status?.workspace);
    case 4:
      return practiceDecided(status);
    case 5:
      return status?.state === "complete";
    default:
      return false;
  }
}

// The quick start (one choice, then Hutch sets itself up) is the default for
// anyone not yet connected; "Set things up myself" switches to the steps.
export function quickStartApplies(status, ui) {
  return !ui?.advanced && !status?.connected && status?.state !== "complete";
}
