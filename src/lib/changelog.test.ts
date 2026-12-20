// Pruebas del registro de cambios: node --experimental-strip-types src/lib/changelog.test.ts
import { readFileSync } from "node:fs";
import { compareVersions, entriesSince, hasUnseenVersion, LAST_SEEN_KEY, markSeen, parseChangelog, whatsNewToShow } from "./changelog.ts";
const eq = (a: unknown, b: unknown, msg: string) => {
  const ok = JSON.stringify(a) === JSON.stringify(b);
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : `${JSON.stringify(a)} != ${JSON.stringify(b)}`);
  if (!ok) process.exitCode = 1;
};
const mem = (init?: string) => {
  const m = new Map<string, string>(init ? [[LAST_SEEN_KEY, init]] : []);
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};

const sample = `# Registro

Texto [enlace](x).

## [0.1.0] - 2026-01-01
### Novedades
- Uno con \`code\` y **negrita**
* Dos con asterisco
  continuación
### Correcciones
- Tres

## [0.2.0] - 2026-02-02
### Mejoras
- Cuatro

[0.2.0]: https://example.com
`;
const p = parseChangelog(sample);
eq(p.map((e) => e.version), ["0.2.0", "0.1.0"], "orden: más nueva primero");
eq(p[1].date, "2026-01-01", "fecha");
eq(p[1].sections.map((s) => s.title), ["Novedades", "Correcciones"], "secciones");
eq(p[1].sections[0].items, ["Uno con `code` y **negrita**", "Dos con asterisco continuación"], "viñetas y texto inline");
eq(p[0].sections[0].items, ["Cuatro"], "enlaces finales ignorados");
eq(parseChangelog("basura\n\n## nada\n- x"), [], "basura -> vacío");
eq(parseChangelog(undefined as unknown as string), [], "undefined -> vacío");

eq(compareVersions("0.10.0", "0.9.0"), 1, "0.10 > 0.9");
eq(compareVersions("v1.0.0", "1.0.0"), 0, "prefijo v");
eq(compareVersions("0.2.1", "0.3.0"), -1, "0.2.1 < 0.3.0");
eq(compareVersions("x", "0.0.0"), 0, "basura = 0.0.0");

const all = parseChangelog(readFileSync(new URL("../../CHANGELOG.md", import.meta.url), "utf8"));
eq(all.map((e) => e.version), ["0.7.0", "0.6.3", "0.6.2", "0.6.1", "0.6.0", "0.5.10", "0.5.9", "0.5.8", "0.5.7", "0.5.6", "0.5.5", "0.5.4", "0.5.3", "0.5.2", "0.5.1", "0.5.0", "0.4.9", "0.4.8", "0.4.7", "0.4.6", "0.4.5", "0.4.4", "0.4.3", "0.4.2", "0.4.1", "0.4.0", "0.3.0", "0.2.1", "0.2.0", "0.1.0"], "CHANGELOG real: versiones");
eq(all.every((e) => e.date && e.sections.length > 0 && e.sections.every((s) => s.items.length > 0)), true, "CHANGELOG real: completo");

eq(entriesSince(all, null, "0.4.0"), [], "sin lastSeen -> []");
eq(entriesSince(all, "0.2.1", "0.4.0").map((e) => e.version), ["0.4.0", "0.3.0"], "desde 0.2.1");
eq(entriesSince(all, "0.2.1", "0.3.0").map((e) => e.version), ["0.3.0"], "no pasa de la actual");
eq(entriesSince(all, "0.4.0", "0.4.0"), [], "al día");

const s1 = mem();
eq(whatsNewToShow(s1, all, "0.4.0", true), [], "instalación nueva -> nada");
eq(s1.getItem(LAST_SEEN_KEY), "0.4.0", "instalación nueva guarda la versión");
const s2 = mem("0.2.0");
eq(whatsNewToShow(s2, all, "0.4.0", false).map((e) => e.version), ["0.4.0", "0.3.0", "0.2.1"], "versiones saltadas");
eq(s2.getItem(LAST_SEEN_KEY), "0.2.0", "no marca hasta que el llamador lo haga");
markSeen(s2, "0.4.0");
eq(whatsNewToShow(s2, all, "0.4.0", false), [], "ya visto -> nada");
eq(whatsNewToShow(mem("0.5.0"), all, "0.4.0", false), [], "bajada de versión -> nada");
eq(whatsNewToShow(mem("garbage"), all, "0.4.0", false).length, 5, "valor basura se trata como 0.0.0");

// Antes de cargar CHANGELOG.md (va en un fragmento aparte): ¿hay una versión sin ver?
const n1 = mem();
eq(hasUnseenVersion(n1, "0.4.0"), false, "instalación nueva: no hay que cargar el historial");
eq(n1.getItem(LAST_SEEN_KEY), "0.4.0", "instalación nueva: la marca vista, como whatsNewToShow");
eq(hasUnseenVersion(mem("0.2.0"), "0.4.0"), true, "actualizada: hay que cargarlo");
eq(hasUnseenVersion(mem("0.4.0"), "0.4.0"), false, "al día");
eq(hasUnseenVersion(mem("0.5.0"), "0.4.0"), false, "bajada de versión");
eq(hasUnseenVersion({ getItem: () => { throw new Error("sin almacenamiento"); }, setItem: () => {} }, "0.4.0"), false, "sin almacenamiento: nada");
