// Pruebas de la lógica de actualizaciones: pnpm test:ui
import { autoExplanation, isManual, kindLabel, relativeTime, showUpdatePill } from "./updates.ts";
import type { UpdateStatus } from "./types.ts";
const eq = (a: unknown, b: unknown, msg: string) => {
  const ok = JSON.stringify(a) === JSON.stringify(b);
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : `${JSON.stringify(a)} != ${JSON.stringify(b)}`);
  if (!ok) process.exitCode = 1;
};
const now = 1_000_000 * 1000;
eq(relativeTime(null, now), "nunca", "sin comprobar");
eq(relativeTime(1_000_000 - 10, now), "hace un momento", "segundos");
eq(relativeTime(1_000_000 - 300, now), "hace 5 min", "minutos");
eq(relativeTime(1_000_000 - 7200, now), "hace 2 h", "horas");
eq(relativeTime(1_000_000 - 86400, now), "hace 1 día", "un día");
eq(relativeTime(1_000_000 - 3 * 86400, now), "hace 3 días", "días");
eq(relativeTime(1_000_000 + 50, now), "hace un momento", "futuro");
eq(kindLabel("deb"), "Paquete .deb", "deb");
eq(kindLabel("appImage"), "AppImage", "appImage");
eq(kindLabel("dev"), "Compilado desde el código", "dev");
eq(autoExplanation("pacman"), "El sistema instala las nuevas versiones cada pocas horas.", "explicación pacman");
eq(autoExplanation("nixSelf"), "Display00 se actualiza solo en segundo plano.", "explicación Nix autoactualizable");
eq(autoExplanation("rpm"), "El sistema instala las nuevas versiones cada pocas horas.", "explicación rpm");
eq(autoExplanation("appImage"), "Display00 se actualiza solo en segundo plano.", "explicación appImage");
// Sin actualización automática (aarch64, musl) no se promete que el sistema la instale.
eq(autoExplanation("deb", false), "En este sistema Display00 no puede actualizarse solo.", "deb sin automática");
eq(autoExplanation("appImage", false), "En este sistema Display00 no puede actualizarse solo.", "appImage sin automática");
eq(autoExplanation("nix", false), "Las actualizaciones se gestionan desde Nix (nixos-rebuild).", "nix conserva su texto");
const s: UpdateStatus = { current: "1", latest: "2", available: true, kind: "nix", automatic: false, instructions: null, lastCheck: null, error: null };
// Regresión: en aarch64 o musl un .deb no se actualiza solo (los binarios publicados son
// x86_64 con glibc) y la interfaz ofrecía «Instalar ahora», que fallaba.
eq(isManual({ ...s, kind: "deb", automatic: false }), true, "deb sin actualización automática: manual");
eq(isManual({ ...s, kind: "deb", automatic: true }), false, "deb automático");
eq(isManual({ ...s, kind: "nix", automatic: false }), true, "nix: manual");
eq(showUpdatePill(s, true), true, "pill manual");
eq(showUpdatePill({ ...s, kind: "deb", automatic: true }, true), false, "pill automática");
eq(showUpdatePill({ ...s, kind: "deb", automatic: true }, false), true, "pill con auto apagado");
eq(showUpdatePill({ ...s, available: false }, false), false, "sin novedad");
eq(showUpdatePill(null, false), false, "sin estado");
