// Pruebas de la fusión del estado de Hyprland con lo editado: pnpm test:ui
import { EDITABLE, editable, mergeMonitors, pickEditable } from "./merge.ts";
import type { Monitor } from "./types.ts";
const eq = (a: unknown, b: unknown, msg: string) => {
  const ok = JSON.stringify(a) === JSON.stringify(b);
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : `${JSON.stringify(a)} != ${JSON.stringify(b)}`);
  if (!ok) process.exitCode = 1;
};
const mon = (id: number, x: number, extra: Partial<Monitor> = {}) =>
  ({ id, name: `M${id}`, x, y: 0, width: 1920, height: 1080, refreshRate: 60, scale: 1, transform: 0, disabled: false, vrr: false, mirror: null, focused: false, availableModes: ["1920x1080@60.00Hz"], ...extra }) as Monitor;

const cur = [mon(1, 0, { focused: true }), mon(2, 1920)];
// Mismo estado: la misma lista (React no repinta nada).
eq(mergeMonitors(cur, cur, cur.map((m) => ({ ...m }))) === cur, true, "sin cambios: misma lista");
// Cambia el foco: solo cambian los dos objetos afectados... y aquí son ambos.
let r = mergeMonitors(cur, cur, [mon(1, 0), mon(2, 1920, { focused: true })]);
eq([r === cur, r[0] === cur[0], r[1].focused], [false, false, true], "foco: nueva lista con el cambio");
// Tres pantallas, cambia solo la tercera: las dos primeras conservan su objeto.
const three = [mon(1, 0), mon(2, 1920), mon(3, 3840)];
r = mergeMonitors(three, three, [mon(1, 0), mon(2, 1920), mon(3, 3840, { focused: true })]);
eq([r[0] === three[0], r[1] === three[1], r[2] === three[2]], [true, true, false], "solo cambia la afectada");
// Editada sin aplicar: conserva lo del usuario aunque Hyprland diga otra cosa.
const orig = [mon(1, 0), mon(2, 1920)];
const edited = [mon(1, 0), mon(2, 2500)];
r = mergeMonitors(edited, orig, [mon(1, 0), mon(2, 1920, { focused: true })]);
eq([r[1].x, r[1].focused], [2500, true], "edición sin aplicar: se conserva");
// Pantalla nueva: aparece.
r = mergeMonitors(cur, cur, [...cur, mon(3, 3840)]);
eq(r.length, 3, "pantalla conectada: se añade");

// Lista única de campos editables: cada uno cuenta como cambio y se conserva al fusionar;
// los demás (foco, modos, id...) vienen siempre de Hyprland.
const changed: Record<(typeof EDITABLE)[number], unknown> = {
  width: 2560, height: 1440, refreshRate: 144, x: 77, y: 33, scale: 1.5, transform: 1, disabled: true, vrr: true, mirror: "M1",
};
for (const k of EDITABLE) {
  const e = { ...mon(2, 1920), [k]: changed[k] } as Monitor;
  eq(editable(e) !== editable(mon(2, 1920)), true, `${k}: cuenta como cambio`);
  const m = mergeMonitors([mon(1, 0), e], orig, [mon(1, 0), mon(2, 1920)]);
  eq(m[1][k], changed[k], `${k}: se conserva al fusionar`);
}
eq(Object.keys(pickEditable(mon(1, 0))), [...EDITABLE], "pickEditable copia exactamente los editables");
eq(editable(mon(1, 0, { focused: true, availableModes: [] })), editable(mon(1, 0)), "el foco y los modos no son cambios");
// Pantalla desconectada: desaparece aunque tuviera cambios sin aplicar.
r = mergeMonitors(edited, orig, [mon(1, 0)]);
eq(r.map((m) => m.name), ["M1"], "pantalla desconectada: se quita");
// El orden lo da Hyprland.
r = mergeMonitors(cur, cur, [mon(2, 1920), mon(1, 0)]);
eq(r.map((m) => m.name), ["M2", "M1"], "orden de Hyprland");
