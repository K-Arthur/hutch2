export function openPrivateChat(state, refreshSidebar, navigate) {
  state.privateNewChat = false;
  refreshSidebar();
  if (state.route.name === "private") return;
  navigate("#/private");
}

export function togglePrivateNew(state, refreshSidebar) {
  state.privateNewChat = !state.privateNewChat;
  refreshSidebar();
}

export async function newChat({ state, api, refreshSidebar, navigate, showError }) {
  if (state.privateNewChat) {
    openPrivateChat(state, refreshSidebar, navigate);
    return;
  }
  try {
    const chat = await api.createChat("hutch");
    state.chats = await api.listChats();
    refreshSidebar();
    navigate(chat.href);
  } catch (error) {
    showError(error);
  }
}

export async function chatWith({ state, api, refreshSidebar, navigate, showError }, assistantId) {
  try {
    const chat = await api.createChat(assistantId);
    state.chats = await api.listChats();
    refreshSidebar();
    navigate(chat.href);
  } catch (error) {
    showError(error);
  }
}
