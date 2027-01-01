// The colours of tg_theme.h, for tests: theme("ACCENT") is 0xAARRGGBB, hex("ACCENT") the same in eight digits, rgb("ACCENT") its three parts
import { readFileSync } from "node:fs";

const TEXT = readFileSync(new URL("../tg_theme.h", import.meta.url), "utf8");

export function theme(name: string): number {
  const value = new RegExp(`^#define THEME_${name} (0x[0-9a-f]{8})u$`, "m").exec(TEXT)?.[1];
  if (!value) throw new Error(`no colour ${name} in tg_theme.h`);
  return Number(value);
}
export const hex = (name: string) => theme(name).toString(16).padStart(8, "0");
export const rgb = (name: string) => [16, 8, 0].map((shift) => (theme(name) >>> shift) & 255);
