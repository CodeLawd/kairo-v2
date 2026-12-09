import { loadFont } from "@remotion/google-fonts/Inter";

// App colours, sampled from a 2× capture of Kairo 2.1.2's Operator view (public/captures/operator-empty.png)
// and crates/kairo-ui-kit/src/tokens.rs (dark theme).
export const k = {
  rail: "#1D1F25",
  top: "#191B20",
  panel: "#1F2127",
  well: "#121418", // tokens.rs:323 surface
  field: "#2A2D34",
  fieldLine: "#41444C",
  pill: "#32353C",
  live: "#000000",
  accent: "#3B82F7", // selected tab in the capture
  accentBtn: "#468DF7",
  accentLight: "#80BEFF", // tokens.rs accent ramp
  green: "#7BC991", // Operator rail icon
  text: "#F4F4F5", // tokens.rs:383
  sub: "#A1A1AA",
  faint: "#71717A",
  warn: "#F5B454",
  red: "#EF5B5B",
} as const;

// The dark around the app and behind the photographs.
export const film = { night: "#0B0D12" } as const;

// Inter is the app's typeface (crates/kairo-ui-kit/assets/fonts) and the film's.
export const font = loadFont("normal", { weights: ["400", "500", "600", "700"], subsets: ["latin"] }).fontFamily;
