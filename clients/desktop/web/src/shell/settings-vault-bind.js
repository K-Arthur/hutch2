// Event bindings for the Vault settings tab. Secret values are read from
// password inputs only at the moment a create or replace request is sent, then
// cleared; they are never stored in state or rendered back.

function notice(ctx, text, isError = false) {
  ctx.state.vaultUi = { notice: text, error: isError };
  return ctx.refreshRoute();
}

async function createRecord(form, ctx) {
  const data = new FormData(form);
  const valueInput = form.querySelector('[name="value"]');
  const payload = {
    id: String(data.get("id") || "").trim(),
    kind: String(data.get("kind") || "").trim(),
    label: String(data.get("label") || "").trim(),
    value: String(data.get("value") || ""),
  };
  const owner = String(data.get("owner") || "").trim();
  if (owner) payload.owner = owner;
  if (valueInput) valueInput.value = "";
  form.querySelector('[name="id"]').value = "";
  form.querySelector('[name="label"]').value = "";
  try {
    const record = await ctx.api.vaultCreate(payload);
    await notice(ctx, `Stored ${record.id}. The value is encrypted at rest and will not be shown again.`);
  } catch (error) {
    await notice(ctx, `Could not store the secret: ${error?.message || String(error)}`, true);
  }
}

async function replaceValue(row, ctx) {
  const input = row.querySelector('[data-vault-value-input]');
  const id = row.dataset.vaultRecord;
  if (!input || !input.value) {
    await notice(ctx, "Type the new value before replacing it.", true);
    return;
  }
  const value = input.value;
  input.value = "";
  try {
    const record = await ctx.api.vaultUpdate(id, { value });
    await notice(ctx, `Replaced the value for ${record.id}; revision ${record.revision}.`);
  } catch (error) {
    await notice(ctx, `Could not replace the value: ${error?.message || String(error)}`, true);
  }
}

async function runAction(ctx, label, call) {
  try {
    const result = await call();
    const detail = result?.checked !== undefined
      ? `checked ${result.checked} record(s), all authenticated`
      : result?.rewrapped !== undefined
        ? `rewrapped ${result.rewrapped} record(s) under ${result.active_key_id}`
        : "done";
    await notice(ctx, `${label}: ${detail}.`);
  } catch (error) {
    await notice(ctx, `${label} failed: ${error?.message || String(error)}`, true);
  }
}

export function bindVault(main, ctx) {
  const root = main.querySelector("[data-vault-settings]");
  if (!root) return;
  root.addEventListener("submit", async (event) => {
    const form = event.target?.closest?.("[data-vault-create]");
    if (!form) return;
    event.preventDefault();
    await createRecord(form, ctx);
  });
  root.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) => item?.dataset && (
      item.dataset.vaultVerify !== undefined ||
      item.dataset.vaultRotate !== undefined ||
      item.dataset.vaultRevoke ||
      item.dataset.vaultDelete ||
      item.dataset.vaultReplace ||
      item.dataset.vaultCapRevoke
    ));
    if (!node) return;
    const data = node.dataset;
    if (data.vaultVerify !== undefined) {
      await runAction(ctx, "Verify", () => ctx.api.vaultVerify());
    } else if (data.vaultRotate !== undefined) {
      await runAction(ctx, "Rotate key", () => ctx.api.vaultRotate());
    } else if (data.vaultRevoke) {
      await runAction(ctx, "Revoke", () => ctx.api.vaultRevoke(data.vaultRevoke));
    } else if (data.vaultDelete) {
      if (!window.confirm(`Delete ${data.vaultDelete}? This removes its encrypted value and cannot be undone.`)) return;
      await runAction(ctx, "Delete", () => ctx.api.vaultDelete(data.vaultDelete));
    } else if (data.vaultReplace) {
      const row = node.closest("[data-vault-record]");
      if (row) await replaceValue(row, ctx);
    } else if (data.vaultCapRevoke) {
      await runAction(ctx, "Revoke capability", () => ctx.api.vaultCapabilityRevoke(data.vaultCapRevoke));
    }
  });
}
