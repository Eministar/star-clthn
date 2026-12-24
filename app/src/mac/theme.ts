import { FluentProviderProps, Theme } from "@fluentui/react-components";

const SYSTEM = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", sans-serif';
const MONO = 'ui-monospace, "SF Mono", Menlo, Monaco, monospace';

/** AppKit metrics and colours on top of Fluent's tokens: San Francisco at
 *  13 px, rounder controls, neutral greys instead of Fluent's. */
export function macTheme(base: Theme, dark: boolean): Theme {
  const text = dark ? "rgba(255, 255, 255, 0.85)" : "rgba(0, 0, 0, 0.85)";
  const secondary = dark ? "rgba(255, 255, 255, 0.55)" : "rgba(0, 0, 0, 0.55)";
  const panel = dark ? "#2c2c2e" : "#ffffff";
  return {
    ...base,
    fontFamilyBase: SYSTEM,
    fontFamilyNumeric: SYSTEM,
    fontFamilyMonospace: MONO,
    fontSizeBase200: "11px",
    lineHeightBase200: "14px",
    fontSizeBase300: "13px",
    lineHeightBase300: "18px",
    fontSizeBase400: "13px",
    lineHeightBase400: "18px",
    fontSizeBase500: "15px",
    lineHeightBase500: "20px",
    fontWeightSemibold: 600,
    borderRadiusSmall: "4px",
    borderRadiusMedium: "6px",
    borderRadiusLarge: "8px",
    borderRadiusXLarge: "12px",
    colorNeutralForeground1: text,
    colorNeutralForeground1Hover: text,
    colorNeutralForeground1Pressed: text,
    colorNeutralForeground1Selected: text,
    colorNeutralForeground2: text,
    colorNeutralForeground2Hover: text,
    colorNeutralForeground2Pressed: text,
    colorNeutralForeground3: secondary,
    colorNeutralForeground4: secondary,
    colorNeutralBackground1: panel,
    colorNeutralBackground1Hover: dark ? "#3a3a3c" : "#f5f5f7",
    colorNeutralBackground1Pressed: dark ? "#48484a" : "#e8e8ed",
    colorNeutralBackground3: dark ? "rgba(255, 255, 255, 0.06)" : "rgba(0, 0, 0, 0.04)",
    colorNeutralStroke1: dark ? "rgba(255, 255, 255, 0.16)" : "rgba(0, 0, 0, 0.14)",
    colorNeutralStroke2: dark ? "rgba(255, 255, 255, 0.1)" : "rgba(0, 0, 0, 0.1)",
    shadow16: "0 0 0 0.5px rgba(0, 0, 0, 0.2), 0 8px 24px rgba(0, 0, 0, 0.2)",
    shadow64: "0 0 0 0.5px rgba(0, 0, 0, 0.25), 0 20px 60px rgba(0, 0, 0, 0.35)",
  };
}

/** Marks buttons with their appearance (mac-primary, mac-secondary, …) for mac.css. */
export const macStyleHooks: FluentProviderProps["customStyleHooks_unstable"] = {
  useButtonStyles_unstable: (state) => {
    const { root, appearance } = state as { root: { className?: string }; appearance: string };
    root.className = `${root.className ?? ""} mac-${appearance}`;
  },
};
