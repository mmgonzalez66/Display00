// Pruebas de la caché de lecturas IPC y del sondeo con la ventana visible: pnpm test:ui
import { cached, pollWhileVisible } from "./ipcCache.ts";

let fail = 0;
const check = (ok: boolean, msg: string, detail = "") => {
  console.log(ok ? "ok  " : "FAIL", msg, ok ? "" : detail);
  if (!ok) fail++;
};
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Carga simulada: cuenta llamadas y se resuelve cuando se le pide. */
function fakeLoad<T>() {
  const pending: { resolve: (v: T) => void; reject: (e: unknown) => void }[] = [];
  const load = () => new Promise<T>((resolve, reject) => void pending.push({ resolve, reject }));
  return { load, pending, get calls() { return pending.length; } };
}

// Una sola petición en vuelo aunque la pidan varios (remontajes seguidos).
{
  const f = fakeLoad<{ n: number }>();
  const c = cached(f.load, 5000);
  const a = c.get();
  const b = c.get();
  check(f.calls === 1, "dos get() a la vez: una sola petición", String(f.calls));
  f.pending[0].resolve({ n: 1 });
  const [va, vb] = await Promise.all([a, b]);
  check(va.n === 1 && vb === va, "los dos reciben el mismo valor");
  check(c.peek()?.n === 1, "peek() devuelve el valor guardado");
}

// Dentro del plazo se sirve de la caché; pasado el plazo, o con fresh, se vuelve a pedir.
{
  let t = 0;
  const f = fakeLoad<number>();
  const c = cached(f.load, 5000, () => t);
  const p = c.get();
  f.pending[0].resolve(1);
  await p;
  t = 4999;
  check((await c.get()) === 1 && f.calls === 1, "antes del plazo: sin petición nueva");
  const fresh = c.get({ fresh: true });
  check(f.calls === 2, "fresh: pide aunque esté en plazo");
  f.pending[1].resolve(2);
  check((await fresh) === 2, "fresh: devuelve lo nuevo");
  t = 4999 + 5000;
  const late = c.get();
  check(f.calls === 3, "pasado el plazo: vuelve a pedir");
  f.pending[2].resolve(3);
  await late;
}

// Sin cambios no se avisa a los suscriptores y se conserva la misma referencia.
{
  const f = fakeLoad<{ a: number }>();
  const c = cached(f.load, 0);
  let notified = 0;
  const un = c.subscribe(() => notified++);
  let p = c.get();
  f.pending[0].resolve({ a: 1 });
  await p;
  const first = c.peek();
  check(notified === 1, "primer valor: un aviso", String(notified));
  p = c.get();
  f.pending[1].resolve({ a: 1 });
  await p;
  check(notified === 1, "mismo contenido: sin aviso", String(notified));
  check(c.peek() === first, "mismo contenido: misma referencia (no re-renderiza)");
  p = c.get();
  f.pending[2].resolve({ a: 2 });
  await p;
  check(notified === 2 && c.peek()?.a === 2, "contenido distinto: aviso y valor nuevo");
  un();
  c.set({ a: 3 });
  check(notified === 2, "tras darse de baja: sin avisos");
}

// Un error no borra el último valor bueno y permite reintentar.
{
  const f = fakeLoad<number>();
  const c = cached(f.load, 0);
  let p = c.get();
  f.pending[0].resolve(7);
  await p;
  p = c.get();
  f.pending[1].reject(new Error("socket"));
  let err = "";
  await p.catch((e) => (err = String(e)));
  check(err.includes("socket"), "el error llega a quien pidió", err);
  check(c.peek() === 7, "el último valor bueno se conserva");
  p = c.get();
  check(f.calls === 3, "tras un error se puede volver a pedir");
  f.pending[2].resolve(8);
  await p;
}

// Un valor puesto a mano (respuesta de guardar) no lo pisa una lectura que empezó antes.
{
  const f = fakeLoad<string>();
  const c = cached(f.load, 0);
  const p = c.get();
  c.set("nuevo");
  f.pending[0].resolve("viejo");
  const v = await p;
  check(c.peek() === "nuevo", "set() durante una lectura: gana set()", String(c.peek()));
  check(v === "nuevo", "la lectura vieja devuelve el valor vigente", v);
}

// fresh con una lectura en vuelo: esa lectura empezó antes del cambio y puede traer lo de antes;
// se vuelve a leer al acabar (una sola vez aunque lo pidan varios) y todos reciben lo nuevo.
{
  const f = fakeLoad<string>();
  const c = cached(f.load, 5000);
  const vieja = c.get();
  const a = c.get({ fresh: true });
  const b = c.get({ fresh: true });
  check(f.calls === 1, "fresh con lectura en vuelo: espera a que acabe", String(f.calls));
  f.pending[0].resolve("antes");
  check((await vieja) === "antes", "la lectura en vuelo recibe lo suyo");
  await sleep(0);
  check(f.calls === 2, "fresh: una lectura más al acabar la anterior (no una por cada fresh)", String(f.calls));
  f.pending[1].resolve("después");
  const [va, vb] = await Promise.all([a, b]);
  check(va === "después" && vb === "después" && c.peek() === "después", "fresh: devuelve lo leído después", `${va} ${vb}`);
  check(c.get() instanceof Promise && f.calls === 2, "sin fresh y dentro del plazo: no vuelve a leer");
}
{
  // Si la lectura en vuelo falla, el fresh lee igualmente.
  const f = fakeLoad<number>();
  const c = cached(f.load, 5000);
  const vieja = c.get().catch(() => "error");
  const a = c.get({ fresh: true });
  f.pending[0].reject(new Error("socket"));
  check((await vieja) === "error", "la lectura en vuelo falla");
  await sleep(0);
  check(f.calls === 2, "fresh tras un fallo: vuelve a leer", String(f.calls));
  f.pending[1].resolve(7);
  check((await a) === 7, "fresh tras un fallo: devuelve lo nuevo");
}

// Sondeo: solo con la ventana visible; al volver a verse, refresca en el acto.
{
  const listeners = new Set<() => void>();
  const doc = {
    hidden: false,
    addEventListener: (_: string, f: () => void) => void listeners.add(f),
    removeEventListener: (_: string, f: () => void) => void listeners.delete(f),
  };
  const fire = () => listeners.forEach((f) => f());
  let ticks = 0;
  const stop = pollWhileVisible(() => ticks++, 20, doc);
  await sleep(70);
  check(ticks >= 2, "visible: sondea", String(ticks));
  doc.hidden = true;
  fire();
  const before = ticks;
  await sleep(80);
  check(ticks === before, "oculta: no sondea", `${before} -> ${ticks}`);
  doc.hidden = false;
  fire();
  check(ticks === before + 1, "al volver a verse: refresca en el acto", `${before} -> ${ticks}`);
  await sleep(50);
  check(ticks >= before + 2, "visible otra vez: sigue sondeando", String(ticks));
  stop();
  const end = ticks;
  check(listeners.size === 0, "stop(): quita el oyente de visibilidad");
  await sleep(60);
  check(ticks === end, "stop(): deja de sondear");
}
{
  // Si arranca oculta, no sondea hasta que se vea.
  const doc = { hidden: true, addEventListener() {}, removeEventListener() {} };
  let ticks = 0;
  const stop = pollWhileVisible(() => ticks++, 10, doc);
  await sleep(40);
  check(ticks === 0, "arranca oculta: no sondea", String(ticks));
  stop();
}

if (fail) process.exitCode = 1;
