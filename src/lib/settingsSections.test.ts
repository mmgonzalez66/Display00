// Pruebas de las secciones de ajustes: pnpm test:ui
import { readFileSync } from "node:fs";
import {
  SETTINGS_SECTIONS, DEFAULT_SECTION, SECTION_STORAGE_KEY, daemonState, normalizeSection, stepSection,
} from "./settingsSections.ts";
import type { SettingsSectionId } from "./settingsSections.ts";

let fail = 0;
const check = (ok: boolean, msg: string, detail = "") => {
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : detail);
  if (!ok) fail++;
};
const ids = SETTINGS_SECTIONS.map((s) => s.id);

check(JSON.stringify(ids) === JSON.stringify(["apariencia", "pantallas", "actualizaciones", "acerca"]), "orden de ids", String(ids));
check(new Set(ids).size === ids.length, "ids únicos");
check(JSON.stringify(SETTINGS_SECTIONS.map((s) => s.label)) === JSON.stringify(["Apariencia", "Pantallas", "Actualizaciones", "Acerca de"]), "labels");
check(SETTINGS_SECTIONS.every((s) => s.label.trim() !== "" && s.description.trim() !== ""), "labels y descripciones no vacías");
check(ids.includes(DEFAULT_SECTION) && DEFAULT_SECTION === "apariencia", "DEFAULT_SECTION válido");
check(SECTION_STORAGE_KEY === "display00.settingsSection", "SECTION_STORAGE_KEY");

for (const id of ids) check(normalizeSection(id) === id, `normalize idempotente: ${id}`);
const alias: [string, SettingsSectionId][] = [["automatizacion", "pantallas"], ["monitores", "pantallas"], ["sistema", "acerca"]];
for (const [a, b] of alias) check(normalizeSection(a) === b, `alias ${a} -> ${b}`);
check(normalizeSection("  APARIENCIA ") === "apariencia", "mayúsculas y espacios");
check(normalizeSection(" Monitores\t") === "pantallas", "alias con mayúsculas y espacios");
check(normalizeSection("SISTEMA") === "acerca", "alias en mayúsculas");
for (const bad of [null, undefined, "", "   ", 42, {}, [], true, "xyz"]) {
  check(normalizeSection(bad) === DEFAULT_SECTION, `basura -> default: ${JSON.stringify(bad)}`);
}

const n = ids.length;
for (let i = 0; i < n; i++) {
  check(stepSection(ids[i], 1) === ids[(i + 1) % n], `siguiente de ${ids[i]}`);
  check(stepSection(ids[i], -1) === ids[(i + n - 1) % n], `anterior de ${ids[i]}`);
}
check(stepSection(ids[n - 1], 1) === ids[0], "vuelta al final");
check(stepSection(ids[0], -1) === ids[n - 1], "vuelta al inicio");
for (const dir of [1, -1] as const) {
  let c = ids[0];
  for (let i = 0; i < n; i++) c = stepSection(c, dir);
  check(c === ids[0], `recorrido completo dir=${dir}`);
}
for (const bad of ["xyz", "", null, undefined, 7]) {
  for (const dir of [1, -1] as const) {
    let r: unknown, threw = false;
    try { r = stepSection(bad as unknown as SettingsSectionId, dir); } catch { threw = true; }
    check(!threw && ids.includes(r as SettingsSectionId), `step inválido ${JSON.stringify(bad)} dir=${dir}`, String(r));
  }
}

// Los literales que App.tsx pasa como initialSection deben ser ids válidos.
const app = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
const literals = new Set<string>();
for (const m of app.matchAll(/setSettingsSection\(\s*"([^"]+)"\s*\)/g)) literals.add(m[1]);
check(literals.size > 0, "App.tsx usa literales de sección");
for (const l of literals) check(ids.includes(l as SettingsSectionId), `App.tsx sección válida: ${l}`);

// Regresión: si el servicio no arrancaba al abrir la app, el error solo iba a stderr y la
// autoconfiguración aparecía activada sin hacer nada.
check(daemonState(true) === "en marcha", "servicio en marcha");
check(daemonState(false) === "parado", "servicio parado");
check(
  daemonState(false, "systemctl falló") === "parado: systemctl falló",
  "servicio parado con su error",
);
check(daemonState(true, "viejo") === "en marcha", "el error ya no cuenta si está en marcha");
check(daemonState(undefined) === "", "backend que no lo informa");

console.log(fail ? `settingsSections.test: ${fail} FAIL` : "settingsSections.test ok");
if (fail) process.exit(1);
