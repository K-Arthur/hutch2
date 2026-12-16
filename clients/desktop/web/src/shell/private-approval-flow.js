export function refusalNotice(error) {
  const value = error || {};
  return {
    code: value.code || "refused",
    message: value.message || "The decision was refused.",
  };
}

export function settledCard(card, state, decision, decidedAt) {
  return {
    ...card,
    state,
    decision,
    decidable: false,
    decided_at: decidedAt || card.decided_at || null,
    target_value: "",
    summary: "",
    command: null,
    what: {
      ...(card.what || {}),
      title: `Private approval ${state}`,
      text: "Approval content is dropped after a private decision; only the decision state remains.",
      preview: "No content is kept for a decided private approval.",
      missing: true,
    },
  };
}

export function mergeCards(serverCards, settledCards) {
  const byId = new Map(serverCards.map((card) => [card.id, card]));
  for (const [id, card] of Object.entries(settledCards)) {
    if (!byId.has(id)) byId.set(id, card);
  }
  return [...byId.values()];
}
