import assert from "node:assert/strict";
import { arrowsMoveMonitor, confirmKeyAction, fitView, radioStep, selectsTile } from "./keys.ts";

assert.equal(confirmKeyAction("Enter", "DIV", false), "keep");
assert.equal(confirmKeyAction("Enter", "BUTTON", false), null);
assert.equal(confirmKeyAction("Enter", "DIV", true), null);
assert.equal(confirmKeyAction("Escape", "BUTTON", false), "revert");
assert.equal(confirmKeyAction("Escape", "BODY", true), null);
assert.equal(confirmKeyAction("a", "BODY", false), null);

const ok = (v: { k: number; ox: number; oy: number }) =>
  assert.ok(Number.isFinite(v.k) && v.k > 0 && Number.isFinite(v.ox) && Number.isFinite(v.oy));
ok(fitView([], { w: 800, h: 500 }, 48));
ok(fitView([{ x: 0, y: 0, w: 0, h: 0 }], { w: 800, h: 500 }, 48)); // sin tamaño
ok(fitView([{ x: 0, y: 0, w: 1920, h: 1080 }], { w: 0, h: 0 }, 48)); // lienzo sin medir
ok(fitView([{ x: -1920, y: -200, w: 1920, h: 1080 }, { x: 0, y: 0, w: 1280, h: 720 }], { w: 800, h: 500 }, 48));
const v = fitView([{ x: 0, y: 0, w: 1000, h: 500 }], { w: 800, h: 500 }, 48);
assert.ok(Math.abs(v.ox + 0 * v.k - (800 - 1000 * v.k) / 2) < 1e-9); // centrado
// Regresión: con el foco en un botón, un radio o una pestaña, las flechas movían la
// pantalla seleccionada (cambios sin querer). Solo en el lienzo o sin foco.
const el = (tagName: string, inCanvas: boolean) => ({ tagName, closest: (s: string) => (inCanvas && s.includes(".monitor") ? {} : null) });
assert.equal(arrowsMoveMonitor(null), true);
assert.equal(arrowsMoveMonitor(el("BODY", false)), true);
assert.equal(arrowsMoveMonitor(el("DIV", true)), true, "tarjeta del lienzo");
assert.equal(arrowsMoveMonitor(el("BUTTON", false)), false, "botón o radio del panel");
assert.equal(arrowsMoveMonitor(el("SUMMARY", false)), false, "«Información del monitor»");
assert.equal(arrowsMoveMonitor(el("INPUT", true)), false, "escribiendo");
assert.equal(arrowsMoveMonitor(el("SELECT", false)), false);

// Grupos de radios: las flechas pasan a la opción siguiente o anterior (circular).
assert.equal(radioStep("ArrowRight", 0, 2), 1);
assert.equal(radioStep("ArrowDown", 0, 3), 1);
assert.equal(radioStep("ArrowRight", 1, 2), 0);
assert.equal(radioStep("ArrowLeft", 0, 3), 2);
assert.equal(radioStep("ArrowUp", 2, 3), 1);
assert.equal(radioStep("Home", 2, 3), 0);
assert.equal(radioStep("End", 0, 3), 2);
assert.equal(radioStep("a", 0, 3), null);
assert.equal(radioStep("End", 2, 3), null, "ya está ahí");
// Las desactivadas se saltan; si no hay otra, nada.
assert.equal(radioStep("ArrowRight", 0, 3, [true, false, true]), 2);
assert.equal(radioStep("ArrowRight", 0, 2, [true, false]), null);
assert.equal(radioStep("End", 0, 3, [true, true, false]), 1);
// Regresión: Intro sobre una tarjeta la elegía siempre, también con Ctrl, y el atajo global
// Ctrl+Intro («Aplicar») dejaba de funcionar con una tarjeta enfocada.
const k = (key: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean }> = {}) =>
  ({ key, ctrlKey: false, metaKey: false, altKey: false, ...mods });
assert.equal(selectsTile(k("Enter")), true);
assert.equal(selectsTile(k(" ")), true);
assert.equal(selectsTile(k("Enter", { ctrlKey: true })), false, "Ctrl+Intro aplica");
assert.equal(selectsTile(k("Enter", { metaKey: true })), false);
assert.equal(selectsTile(k(" ", { altKey: true })), false);
assert.equal(selectsTile(k("a")), false);
console.log("keys.test ok");
