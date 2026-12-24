import { BrandVariants, createDarkTheme, createLightTheme, Theme } from "@fluentui/react-components";

import { isMac } from "./platform";
import { macTheme } from "./mac/theme";

const FONT = '"Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", system-ui, sans-serif';
const FALLBACK_ACCENT = isMac ? "#007aff" : "#0f6cbd";

function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)) as [number, number, number];
}

function mix(a: [number, number, number], b: [number, number, number], t: number): string {
  const c = a.map((v, i) => Math.round(v + (b[i] - v) * t));
  return "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
}

/** Builds a Fluent brand ramp (10 … 160) around the system accent colour (= shade 80). */
export function brandFromAccent(accent: string | null): BrandVariants {
  const base = hexToRgb(/^#[0-9a-f]{6}$/i.test(accent ?? "") ? accent! : FALLBACK_ACCENT);
  const black: [number, number, number] = [0, 0, 0];
  const white: [number, number, number] = [255, 255, 255];
  const ramp: Record<number, string> = {};
  for (let i = 1; i <= 16; i++) {
    const shade = i * 10;
    if (shade < 80) ramp[shade] = mix(base, black, ((80 - shade) / 70) * 0.85);
    else if (shade === 80) ramp[shade] = mix(base, black, 0);
    else ramp[shade] = mix(base, white, ((shade - 80) / 80) * 0.85);
  }
  return ramp as unknown as BrandVariants;
}

export function buildTheme(accent: string | null, dark: boolean): Theme {
  const brand = brandFromAccent(accent);
  const theme = dark ? createDarkTheme(brand) : createLightTheme(brand);
  if (dark) {
    // Fluent's dark theme uses lighter brand shades for foreground accents.
    theme.colorBrandForeground1 = brand[110];
    theme.colorBrandForeground2 = brand[120];
    theme.colorCompoundBrandStroke = brand[100];
    if (isMac) theme.colorBrandBackground = brand[90]; // system colours are lighter in dark mode
  }
  return isMac ? macTheme(theme, dark) : { ...theme, fontFamilyBase: FONT };
}
