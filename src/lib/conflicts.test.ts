// Pruebas de los helpers de conflictos: pnpm test:ui
import { groupConflicts, isNoHyprland, lineRange, restoreSummary, takeoverSummary } from "./conflicts.ts";
import type { Conflict } from "./types.ts";
const eq = (a: unknown, b: unknown, msg: string) => {
  const ok = JSON.stringify(a) === JSON.stringify(b);
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : `${JSON.stringify(a)} != ${JSON.stringify(b)}`);
  if (!ok) process.exitCode = 1;
};
const c = (file: string, startLine: number, endLine = startLine): Conflict => ({
  file, startLine, endLine, text: "x", kind: "monitorRule",
});
const g = groupConflicts([c("a", 9), c("b", 1), c("a", 2, 4)]);
eq(g.map((x) => x.file), ["a", "b"], "agrupa por archivo en orden de aparición");
eq(g[0].items.map((x) => x.startLine), [2, 9], "ordena por línea");
eq([lineRange(c("a", 3)), lineRange(c("a", 3, 6))], ["3", "3–6"], "rango de líneas");
const base = { disabled: 1, files: ["a"], backups: ["a.bak"], includeAdded: false, monitorsFile: "m", autoConfigure: true, warning: null };
eq(takeoverSummary(base), "1 regla desactivada en 1 archivo. Copia de seguridad creada.", "resumen singular");
eq(takeoverSummary({ ...base, disabled: 3, files: ["a", "b"], backups: [] }), "3 reglas desactivadas en 2 archivos.", "resumen plural");
eq(
  takeoverSummary({ ...base, autoConfigure: false, warning: "No se pudo activar la autoconfiguración: x." }),
  "1 regla desactivada en 1 archivo. Copia de seguridad creada. No se pudo activar la autoconfiguración: x.",
  "resumen con aviso",
);
eq(restoreSummary(2), "2 líneas restauradas", "restauradas");
eq([isNoHyprland("Error: Hyprland no está en ejecución"), isNoHyprland("otro")], [true, false], "detecta Hyprland parado");
