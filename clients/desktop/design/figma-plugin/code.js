const WEIGHTS = {
  Thin: 100,
  ExtraLight: 200,
  UltraLight: 200,
  Light: 300,
  Regular: 400,
  Medium: 500,
  SemiBold: 600,
  Bold: 700,
  ExtraBold: 800,
  Black: 900,
  UltraBlack: 900,
};

figma.showUI(__html__, { width: 760, height: 640 });

function cssColour(value) {
  if (!value || typeof value !== "object") return null;
  const red = Math.round(value.r * 255);
  const green = Math.round(value.g * 255);
  const blue = Math.round(value.b * 255);
  const alpha = value.a === undefined ? 1 : value.a;
  if (alpha >= 1) {
    const hex = [red, green, blue]
      .map((part) => part.toString(16).padStart(2, "0"))
      .join("");
    return `#${hex}`;
  }
  return `rgba(${red},${green},${blue},${alpha.toFixed(2)})`;
}

function resolveValue(variable, modeId, variables, seen = []) {
  if (!variable) return null;
  let value = variable.valuesByMode[modeId];
  if (value === undefined) value = Object.values(variable.valuesByMode)[0];
  if (value && typeof value === "object" && value.type === "VARIABLE_ALIAS") {
    if (seen.indexOf(value.id) !== -1) return null;
    const target = variables.find((item) => item.id === value.id);
    return resolveValue(target, modeId, variables, seen.concat([value.id]));
  }
  return value;
}

function collectionModes(collections) {
  const result = {};
  for (const collection of collections) {
    result[collection.id] = {
      byId: Object.fromEntries(collection.modes.map((mode) => [mode.modeId, mode.name])),
      byName: Object.fromEntries(collection.modes.map((mode) => [mode.name, mode.modeId])),
      defaultModeId: collection.defaultModeId,
      name: collection.name,
    };
  }
  return result;
}

function buildColors(collections, variables) {
  const modes = collectionModes(collections);
  return variables
    .filter((variable) => variable.resolvedType === "COLOR")
    .filter((variable) => {
      const collection = modes[variable.variableCollectionId];
      return collection && (collection.name === "color" || collection.name === "web");
    })
    .map((variable) => {
      const collection = modes[variable.variableCollectionId];
      const values = {};
      for (const [modeId, modeName] of Object.entries(collection.byId)) {
        const resolved = resolveValue(variable, modeId, variables);
        const css = cssColour(resolved);
        if (css) values[modeName] = css;
      }
      return { name: variable.name, collection: collection.name, values };
    });
}

function buildScale(collections, variables, name) {
  const modes = collectionModes(collections);
  const collection = Object.values(modes).find((item) => item.name === name);
  if (!collection) return [];
  return variables
    .filter((variable) => variable.variableCollectionId === Object.keys(modes).find(
      (id) => modes[id].name === name,
    ))
    .map((variable) => {
      const value = variable.valuesByMode[collection.defaultModeId];
      const resolved = value && value.type === "VARIABLE_ALIAS"
        ? resolveValue(variable, collection.defaultModeId, variables)
        : value;
      return { name: variable.name, value: typeof resolved === "number" ? resolved : null };
    })
    .filter((item) => item.value !== null);
}

function weightOf(style) {
  const variation = style.fontName.variationSettings;
  if (variation && variation.wght) return Number(variation.wght);
  const name = String(style.fontName.style || "").replace(" Italic", "");
  return WEIGHTS[name] || 400;
}

function percent(value, fontSize) {
  if (!value) return 0;
  if (value.unit === "PERCENT") return Number(value.value.toFixed(2));
  if (value.unit === "PIXELS") return Number(((value.value / fontSize) * 100).toFixed(2));
  return 100;
}

function buildTextStyles(styles) {
  return styles.map((style) => ({
    name: style.name,
    family: style.fontName.family,
    style: style.fontName.style,
    weight: weightOf(style),
    size: style.fontSize,
    lineHeight: percent(style.lineHeight, style.fontSize),
    tracking: style.letterSpacing ? percent(style.letterSpacing, style.fontSize) : 0,
    textCase: style.textCase === "UPPER" ? "UPPER" : "ORIGINAL",
  }));
}

function buildComponentSets() {
  try {
    return figma.currentPage
      .findAll((node) => node.type === "COMPONENT_SET")
      .map((node) => ({
        name: node.name,
        variants: node.children
          .filter((child) => child.type === "COMPONENT")
          .map((child) => child.name),
      }));
  } catch (error) {
    return [];
  }
}

async function svgOf(node) {
  const bytes = await node.exportAsync({ format: "SVG", svgOutlineText: true, svgIdAttribute: false });
  return String.fromCharCode.apply(null, Array.from(bytes));
}

async function buildAssets() {
  const assets = { avatars: {}, icons: {}, note: "" };
  try {
    const avatarFrame = await figma.getNodeByIdAsync("16:224");
    if (avatarFrame) {
      for (const node of avatarFrame.children) {
        if (node.type !== "COMPONENT") continue;
        const match = node.name.match(/resident=([^,]+), state=([^,]+)/);
        if (!match) continue;
        assets.avatars[`${match[1].trim()}-${match[2].trim()}`] = await svgOf(node);
      }
    }
    const iconFrame = await figma.getNodeByIdAsync("24:2");
    if (iconFrame) {
      for (const node of iconFrame.findAll((child) => child.type === "COMPONENT")) {
        if (!node.name.startsWith("icon/")) continue;
        assets.icons[node.name.slice("icon/".length)] = await svgOf(node);
      }
    }
  } catch (error) {
    assets.note = `Asset export skipped: ${error}`;
  }
  return assets;
}

async function exportAll() {
  const collections = await figma.variables.getLocalVariableCollectionsAsync();
  const variables = await figma.variables.getLocalVariablesAsync();
  const textStyles = await figma.getLocalTextStylesAsync();
  const assets = await buildAssets();
  return {
    format: "hutch-figma-export/1",
    meta: {
      fileKey: figma.fileKey || "unknown",
      fileName: figma.root.name,
      exportedAt: new Date().toISOString(),
      exporter: "clients/desktop/design/figma-plugin/code.js",
      note: "Values read from the finished Figma file through the checked-in exporter. Generated input, not hand-authored.",
    },
    collections: collections.map((collection) => ({
      name: collection.name,
      modes: collection.modes.map((mode) => mode.name),
      defaultMode: collection.modes.find((mode) => mode.modeId === collection.defaultModeId)?.name || collection.modes[0]?.name,
    })),
    colors: buildColors(collections, variables),
    radius: buildScale(collections, variables, "radius"),
    spacing: buildScale(collections, variables, "spacing"),
    componentColors: [
      {
        name: "warning-ink",
        value: "#1f1503",
        source: "Button kind=warn label in 02 Desktop app / 0 Components",
      },
    ],
    textStyles: buildTextStyles(textStyles),
    componentSets: buildComponentSets(),
    assets,
  };
}

figma.ui.onmessage = async (message) => {
  if (message.type !== "export") return;
  try {
    const data = await exportAll();
    const summary = `Exported ${data.colors.length} colours, ${data.radius.length} radii, `
      + `${data.spacing.length} spacing values, ${data.textStyles.length} text styles, `
      + `${Object.keys(data.assets.avatars).length} avatars and ${Object.keys(data.assets.icons).length} icons.`;
    figma.ui.postMessage({ type: "result", json: JSON.stringify(data, null, 2), summary });
  } catch (error) {
    figma.ui.postMessage({ type: "error", message: `Export failed: ${error}` });
  }
};
