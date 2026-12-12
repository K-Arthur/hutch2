function parse(value) {
  const input = String(value).trim();
  if (input.startsWith("#")) {
    const digits = input.length === 4
      ? input.slice(1).split("").map((char) => char + char).join("")
      : input.slice(1);
    return [
      parseInt(digits.slice(0, 2), 16),
      parseInt(digits.slice(2, 4), 16),
      parseInt(digits.slice(4, 6), 16),
      1,
    ];
  }
  const parts = input.slice(input.indexOf("(") + 1, -1).split(",").map((part) => part.trim());
  return [Number(parts[0]), Number(parts[1]), Number(parts[2]), parts.length > 3 ? Number(parts[3]) : 1];
}

function composite(foreground, background) {
  const alpha = foreground[3];
  return [
    foreground[0] * alpha + background[0] * (1 - alpha),
    foreground[1] * alpha + background[1] * (1 - alpha),
    foreground[2] * alpha + background[2] * (1 - alpha),
    1,
  ];
}

function luminance(color) {
  const channel = (value) => {
    const v = value / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2]);
}

export function ratio(foreground, background) {
  const fg = parse(foreground);
  const bg = parse(background);
  const solidBg = bg[3] < 1 ? composite(bg, [255, 255, 255, 1]) : bg;
  const solidFg = fg[3] < 1 ? composite(fg, solidBg) : fg;
  const a = luminance(solidFg);
  const b = luminance(solidBg);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

export function contrastReport(tokens, spec) {
  return spec.contrastPairs.map((pair) => {
    const dark = ratio(tokens.color.dark[pair.foreground], tokens.color.dark[pair.background]);
    const light = ratio(tokens.color.light[pair.foreground], tokens.color.light[pair.background]);
    const pass = dark >= pair.threshold && light >= pair.threshold;
    return {
      ...pair,
      dark: Number(dark.toFixed(2)),
      light: Number(light.toFixed(2)),
      pass,
    };
  });
}
