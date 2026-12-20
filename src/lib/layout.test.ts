// Pruebas de la lógica de disposición: node --experimental-strip-types src/lib/layout.test.ts
import { duplicateLabels, enablePatch, hasMode, layoutProblem, parseCoord, parseModes } from "./layout.ts";
const eq = (a: unknown, b: unknown, msg: string) => {
  const ok = JSON.stringify(a) === JSON.stringify(b);
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : `${JSON.stringify(a)} != ${JSON.stringify(b)}`);
  if (!ok) process.exitCode = 1;
};
const mon = (name: string, extra: Partial<{ disabled: boolean; mirror: string | null; width: number; height: number; scale: number }> = {}) => ({
  name, disabled: false, mirror: null, width: 1920, height: 1080, scale: 1, ...extra,
});

// Monitor recién conectado: Hyprland lo lista un instante sin modo (0x0).
eq(hasMode({ width: 1920, height: 1080 }), true, "con modo");
eq(hasMode({ width: 0, height: 0 }), false, "0x0: sin modo");
eq(hasMode({ width: 1920, height: 0 }), false, "alto 0: sin modo");
// El backend (validate_layout) también lo rechaza, con su propio texto.
eq(layoutProblem([mon("HDMI-A-1"), mon("DP-1", { width: 0, height: 0 })]), "Modo o escala no válidos en DP-1", "sin modo: no se aplica");
eq(layoutProblem([mon("HDMI-A-1"), mon("DP-1", { scale: 0 })]), "Modo o escala no válidos en DP-1", "escala 0: no se aplica");
eq(layoutProblem([mon("HDMI-A-1"), mon("DP-1", { width: 0, height: 0, disabled: true })]), null, "desactivada sin modo: se puede aplicar");
eq(layoutProblem([mon("HDMI-A-1"), mon("DP-1")]), null, "dos pantallas normales");
eq(layoutProblem([{ name: "A", disabled: false, mirror: null }]), null, "sin medidas (llamadas antiguas): no se comprueba el modo");
eq(layoutProblem([]), "No hay pantallas que aplicar", "sin pantallas");
eq(layoutProblem([mon("A", { disabled: true })]), "Debe quedar al menos una pantalla activa", "todas desactivadas");
eq(
  layoutProblem([mon("A"), mon("B", { mirror: "B" })]),
  "B no puede duplicar B: elige otra pantalla activa que no sea un duplicado",
  "duplicarse a sí misma",
);

// Regresión: una pantalla desactivada desde el arranque de Hyprland no tiene modo (0x0);
// «Usar esta pantalla» solo la activaba y la disposición no se podía aplicar.
eq(parseModes(["2560x1440@59.95Hz", "basura", "1920x1080@60.00Hz"]).length, 2, "modos: ignora lo que no entiende");
eq(
  enablePatch({ width: 0, height: 0, scale: 1, availableModes: ["1920x1080@144.00Hz", "2560x1440@59.95Hz", "2560x1440@143.97Hz"] }),
  { disabled: false, width: 2560, height: 1440, refreshRate: 143.97, scale: 1 },
  "reactivar sin modo: la mayor resolución y, en ella, la mayor frecuencia",
);
eq(
  enablePatch({ width: 0, height: 0, scale: 0, availableModes: ["1920x1080@60.00Hz"] }).scale,
  1,
  "reactivar sin modo ni escala: escala 1",
);
eq(enablePatch({ width: 1920, height: 1080, scale: 1.5, availableModes: ["3840x2160@60.00Hz"] }), { disabled: false }, "reactivar con modo: se conserva");
eq(enablePatch({ width: 0, height: 0, scale: 1, availableModes: [] }), { disabled: false }, "sin modos anunciados: no se inventa ninguno");

// Nombres repetidos (dos monitores iguales sin n.º de serie, portátil de doble pantalla).
eq([...duplicateLabels(["Dell U2720Q", "Pantalla del portátil", "Dell U2720Q"])], ["Dell U2720Q"], "gemelos detectados");
eq(duplicateLabels(["AOC", "BenQ"]).size, 0, "sin repetidos");
eq([...duplicateLabels(["X", "X", "X"])], ["X"], "tres iguales: una sola entrada");

eq(parseCoord(" -12 "), -12, "coordenada con espacios");
eq(parseCoord("12a"), null, "coordenada no numérica");
eq(parseCoord("100001"), null, "coordenada fuera de rango");

// Tabla compartida con validate_layout (src-tauri/src/lib.rs): los dos lados dan el mismo
// veredicto, salvo donde la tabla dice que la interfaz difiere a propósito («ui»).
{
  const { readFileSync } = await import("node:fs");
  type Pantalla = Partial<ReturnType<typeof mon>> & { name: string };
  const tabla: { casos: { caso: string; pantallas: Pantalla[]; ok: boolean; ui?: boolean }[] } = JSON.parse(
    readFileSync(new URL("./layout-cases.json", import.meta.url), "utf8"),
  );
  for (const c of tabla.casos) {
    const ms = c.pantallas.map((p) => mon(p.name, p));
    eq(layoutProblem(ms) === null, c.ui ?? c.ok, `tabla compartida: ${c.caso}`);
  }
}
