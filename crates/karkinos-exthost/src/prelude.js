// Preludio del host de extensiones (ADR-001, decisiones 4 y 5).
//
// Se evalúa una vez por runtime. Recibe `native` (funciones de Rust que no
// quedan expuestas en `globalThis`) y devuelve `{ requireFrom, purgeIncomplete }`.
//
// - `native.resolve(root, dirname, request)` → `[filename, dirname, isJson]`;
//   confina la ruta al directorio de la extensión `root` o lanza.
// - `native.compile(root, filename)` → función envoltorio CommonJS (desde la
//   caché de bytecode si existe).
// - `native.readJson(root, filename)` → valor JSON.
// - `native.log(level, message)` → notificación `Log`.
(function (native) {
  'use strict';

  // ---------------------------------------------------------------------
  // util
  // ---------------------------------------------------------------------

  function inspect(value, depth, seen) {
    if (depth === undefined) depth = 2;
    if (seen === undefined) seen = [];
    switch (typeof value) {
      case 'string':
        return "'" + value.replace(/\\/g, '\\\\').replace(/'/g, "\\'").replace(/\n/g, '\\n') + "'";
      case 'number':
        return Object.is(value, -0) ? '-0' : String(value);
      case 'bigint':
        return String(value) + 'n';
      case 'undefined':
      case 'boolean':
        return String(value);
      case 'symbol':
        return value.toString();
      case 'function':
        return value.name ? '[Function: ' + value.name + ']' : '[Function (anonymous)]';
    }
    if (value === null) return 'null';
    if (value instanceof Error) return value.stack ? String(value.name) + ': ' + value.message + '\n' + value.stack.trimEnd() : String(value);
    if (value instanceof Date) return value.toISOString();
    if (value instanceof RegExp) return String(value);
    if (seen.indexOf(value) !== -1) return '[Circular]';
    if (Array.isArray(value)) {
      if (value.length === 0) return '[]';
      if (depth < 0) return '[Array]';
      seen.push(value);
      const items = value.map((v) => inspect(v, depth - 1, seen));
      seen.pop();
      return '[ ' + items.join(', ') + ' ]';
    }
    const keys = Object.keys(value);
    const ctor = value.constructor && value.constructor !== Object ? value.constructor.name + ' ' : '';
    if (keys.length === 0) return ctor + '{}';
    if (depth < 0) return '[Object]';
    seen.push(value);
    const parts = keys.map((k) => {
      const key = /^[A-Za-z_$][\w$]*$/.test(k) ? k : inspect(k);
      return key + ': ' + inspect(value[k], depth - 1, seen);
    });
    seen.pop();
    return ctor + '{ ' + parts.join(', ') + ' }';
  }

  function formatArg(value) {
    return typeof value === 'string' ? value : inspect(value);
  }

  function format(first) {
    const args = arguments;
    let i = 1;
    let out;
    if (typeof first === 'string') {
      out = first.replace(/%[sdifjoO%]/g, (token) => {
        if (token === '%%') return '%';
        if (i >= args.length) return token;
        const arg = args[i++];
        switch (token) {
          case '%s':
            return typeof arg === 'string' ? arg : typeof arg === 'object' && arg !== null ? inspect(arg, 0) : String(arg);
          case '%d':
            return typeof arg === 'object' && arg !== null ? 'NaN' : String(Number(arg));
          case '%i':
            return String(parseInt(arg, 10));
          case '%f':
            return String(parseFloat(arg));
          case '%j':
            try {
              return JSON.stringify(arg);
            } catch (e) {
              return '[Circular]';
            }
          default:
            return inspect(arg);
        }
      });
    } else {
      out = args.length === 0 ? '' : formatArg(first);
    }
    for (; i < args.length; i++) out += ' ' + formatArg(args[i]);
    return out;
  }

  function inherits(ctor, superCtor) {
    if (typeof ctor !== 'function' || typeof superCtor !== 'function') {
      throw new TypeError('util.inherits expects two constructors');
    }
    Object.defineProperty(ctor, 'super_', { value: superCtor, writable: true, configurable: true });
    Object.setPrototypeOf(ctor.prototype, superCtor.prototype);
  }

  const promisifyCustom = Symbol.for('nodejs.util.promisify.custom');

  function promisify(fn) {
    if (typeof fn !== 'function') throw new TypeError('util.promisify expects a function');
    if (fn[promisifyCustom]) return fn[promisifyCustom];
    return function () {
      const self = this;
      const args = Array.prototype.slice.call(arguments);
      return new Promise((resolve, reject) => {
        args.push((err, value) => (err ? reject(err) : resolve(value)));
        fn.apply(self, args);
      });
    };
  }
  promisify.custom = promisifyCustom;

  const util = { format, inherits, inspect, promisify };

  // ---------------------------------------------------------------------
  // path (POSIX)
  // ---------------------------------------------------------------------

  function normalizeSegments(path, absolute) {
    const out = [];
    for (const part of path.split('/')) {
      if (part === '' || part === '.') continue;
      if (part === '..') {
        if (out.length > 0 && out[out.length - 1] !== '..') out.pop();
        else if (!absolute) out.push('..');
      } else {
        out.push(part);
      }
    }
    return out;
  }

  function assertPath(p) {
    if (typeof p !== 'string') throw new TypeError('The "path" argument must be of type string');
  }

  const path = {
    sep: '/',
    delimiter: ':',
    isAbsolute(p) {
      assertPath(p);
      return p.startsWith('/');
    },
    normalize(p) {
      assertPath(p);
      if (p === '') return '.';
      const absolute = p.startsWith('/');
      const trailing = p.endsWith('/');
      let out = normalizeSegments(p, absolute).join('/');
      if (out === '' && !absolute) out = '.';
      if (out !== '' && trailing) out += '/';
      return (absolute ? '/' : '') + out;
    },
    join() {
      const parts = Array.prototype.filter.call(arguments, (p) => {
        assertPath(p);
        return p !== '';
      });
      return parts.length === 0 ? '.' : path.normalize(parts.join('/'));
    },
    resolve() {
      let resolved = '';
      for (let i = arguments.length - 1; i >= 0 && !resolved.startsWith('/'); i--) {
        assertPath(arguments[i]);
        if (arguments[i] !== '') resolved = arguments[i] + (resolved ? '/' + resolved : '');
      }
      if (!resolved.startsWith('/')) resolved = '/' + resolved;
      return '/' + normalizeSegments(resolved, true).join('/');
    },
    relative(from, to) {
      const a = normalizeSegments(path.resolve(from), true);
      const b = normalizeSegments(path.resolve(to), true);
      let i = 0;
      while (i < a.length && i < b.length && a[i] === b[i]) i++;
      return a.slice(i).map(() => '..').concat(b.slice(i)).join('/');
    },
    dirname(p) {
      assertPath(p);
      if (p === '') return '.';
      const trimmed = p.length > 1 ? p.replace(/\/+$/, '') : p;
      const idx = trimmed.lastIndexOf('/');
      if (idx === -1) return '.';
      if (idx === 0) return '/';
      return trimmed.slice(0, idx);
    },
    basename(p, ext) {
      assertPath(p);
      const trimmed = p.length > 1 ? p.replace(/\/+$/, '') : p;
      let base = trimmed.slice(trimmed.lastIndexOf('/') + 1);
      if (ext !== undefined && base.endsWith(ext) && base !== ext) base = base.slice(0, -ext.length);
      return base;
    },
    extname(p) {
      const base = path.basename(p);
      const idx = base.lastIndexOf('.');
      return idx <= 0 ? '' : base.slice(idx);
    },
    parse(p) {
      const root = p.startsWith('/') ? '/' : '';
      const base = path.basename(p);
      const ext = path.extname(p);
      let dir = path.dirname(p);
      if (dir === '.' && !p.includes('/')) dir = '';
      return { root, dir, base, ext, name: ext ? base.slice(0, -ext.length) : base };
    },
    format(obj) {
      const dir = obj.dir || obj.root || '';
      const base = obj.base || (obj.name || '') + (obj.ext || '');
      if (!dir) return base;
      return dir === obj.root ? dir + base : dir + '/' + base;
    },
  };
  path.posix = path;

  // ---------------------------------------------------------------------
  // events
  // ---------------------------------------------------------------------

  function EventEmitter() {
    this._events = new Map();
    this._maxListeners = undefined;
  }

  function listenersOf(emitter, name) {
    if (!emitter._events) emitter._events = new Map();
    let list = emitter._events.get(name);
    if (!list) {
      list = [];
      emitter._events.set(name, list);
    }
    return list;
  }

  EventEmitter.prototype.on = function (name, listener) {
    if (typeof listener !== 'function') throw new TypeError('The "listener" argument must be a function');
    listenersOf(this, name).push({ listener, once: false });
    return this;
  };
  EventEmitter.prototype.addListener = EventEmitter.prototype.on;
  EventEmitter.prototype.prependListener = function (name, listener) {
    listenersOf(this, name).unshift({ listener, once: false });
    return this;
  };
  EventEmitter.prototype.once = function (name, listener) {
    if (typeof listener !== 'function') throw new TypeError('The "listener" argument must be a function');
    listenersOf(this, name).push({ listener, once: true });
    return this;
  };
  EventEmitter.prototype.off = function (name, listener) {
    const list = this._events && this._events.get(name);
    if (list) {
      const idx = list.findIndex((entry) => entry.listener === listener);
      if (idx !== -1) list.splice(idx, 1);
      if (list.length === 0) this._events.delete(name);
    }
    return this;
  };
  EventEmitter.prototype.removeListener = EventEmitter.prototype.off;
  EventEmitter.prototype.removeAllListeners = function (name) {
    if (!this._events) return this;
    if (name === undefined) this._events.clear();
    else this._events.delete(name);
    return this;
  };
  EventEmitter.prototype.emit = function (name) {
    const list = this._events && this._events.get(name);
    if (!list || list.length === 0) {
      if (name === 'error') throw arguments[1] instanceof Error ? arguments[1] : new Error('Unhandled error event');
      return false;
    }
    const args = Array.prototype.slice.call(arguments, 1);
    for (const entry of list.slice()) {
      if (entry.once) this.off(name, entry.listener);
      entry.listener.apply(this, args);
    }
    return true;
  };
  EventEmitter.prototype.listeners = function (name) {
    const list = this._events && this._events.get(name);
    return list ? list.map((entry) => entry.listener) : [];
  };
  EventEmitter.prototype.listenerCount = function (name) {
    const list = this._events && this._events.get(name);
    return list ? list.length : 0;
  };
  EventEmitter.prototype.eventNames = function () {
    return this._events ? Array.from(this._events.keys()) : [];
  };
  EventEmitter.prototype.setMaxListeners = function (n) {
    this._maxListeners = n;
    return this;
  };
  EventEmitter.prototype.getMaxListeners = function () {
    return this._maxListeners === undefined ? 10 : this._maxListeners;
  };
  EventEmitter.EventEmitter = EventEmitter;
  EventEmitter.defaultMaxListeners = 10;

  // ---------------------------------------------------------------------
  // vscode (stub de la fase 2: la API llega en fases, decisión 4)
  // ---------------------------------------------------------------------

  // Propiedades que el código generado consulta sin usar la API (`__esModule`
  // de TypeScript, `then` al esperar un valor...): devuelven `undefined`.
  const vscodeProbes = new Set(['then', '__esModule', 'default', 'toJSON', 'inspect', 'constructor']);
  const vscode = new Proxy(Object.create(null), {
    get(target, prop) {
      if (typeof prop === 'symbol' || vscodeProbes.has(prop)) return undefined;
      throw new Error('vscode.' + String(prop) + ' is not supported yet by the Karkinos extension host');
    },
    set(target, prop) {
      throw new Error('vscode.' + String(prop) + ' cannot be assigned');
    },
  });

  // ---------------------------------------------------------------------
  // console
  // ---------------------------------------------------------------------

  function logger(level) {
    return function () {
      native.log(level, format.apply(null, arguments));
    };
  }
  globalThis.console = {
    log: logger(0),
    debug: logger(0),
    info: logger(1),
    warn: logger(2),
    error: logger(3),
  };
  if (globalThis.global === undefined) globalThis.global = globalThis;

  // ---------------------------------------------------------------------
  // require
  // ---------------------------------------------------------------------

  const builtins = new Map([
    ['path', path],
    ['events', EventEmitter],
    ['util', util],
    ['vscode', vscode],
  ]);

  // Built-ins de Node que todavía no existen: error claro en vez de buscar
  // un paquete con ese nombre.
  const pendingBuiltins = new Set([
    'assert', 'async_hooks', 'buffer', 'child_process', 'cluster', 'console', 'constants',
    'crypto', 'dgram', 'diagnostics_channel', 'dns', 'domain', 'fs', 'fs/promises', 'http',
    'http2', 'https', 'inspector', 'module', 'net', 'os', 'path/posix', 'path/win32',
    'perf_hooks', 'process', 'punycode', 'querystring', 'readline', 'repl', 'stream',
    'stream/promises', 'string_decoder', 'sys', 'timers', 'timers/promises', 'tls', 'tty',
    'url', 'util/types', 'v8', 'vm', 'wasi', 'worker_threads', 'zlib',
  ]);

  const moduleCache = new Map();

  function makeRequire(root, dirname) {
    function require(request) {
      if (typeof request !== 'string') throw new TypeError('require() expects a string');
      return requireFrom(root, dirname, request);
    }
    require.resolve = function (request) {
      if (builtins.has(request)) return request;
      return native.resolve(root, dirname, request)[0];
    };
    return require;
  }

  function requireFrom(root, dirname, request) {
    const isNodeScheme = request.startsWith('node:');
    const name = isNodeScheme ? request.slice(5) : request;
    const builtin = builtins.get(name);
    // `node:vscode` no existe: solo `vscode` a secas.
    if (builtin !== undefined && !(isNodeScheme && name === 'vscode')) return builtin;
    if (isNodeScheme || pendingBuiltins.has(name)) {
      throw new Error('module not supported yet: ' + name);
    }

    const resolved = native.resolve(root, dirname, request);
    const filename = resolved[0];
    const cached = moduleCache.get(filename);
    if (cached !== undefined) return cached.exports;

    const module = { id: filename, filename, path: resolved[1], exports: {}, loaded: false };
    moduleCache.set(filename, module);
    try {
      if (resolved[2]) {
        module.exports = native.readJson(root, filename);
      } else {
        const wrapper = native.compile(root, filename);
        wrapper.call(module.exports, module.exports, makeRequire(root, resolved[1]), module, filename, resolved[1]);
      }
    } catch (e) {
      moduleCache.delete(filename);
      throw e;
    }
    module.loaded = true;
    return module.exports;
  }

  // Tras una interrupción del watchdog el `catch` de `requireFrom` no se
  // ejecuta: Rust llama a esto para olvidar los módulos a medio evaluar.
  function purgeIncomplete() {
    for (const [filename, module] of moduleCache) {
      if (!module.loaded) moduleCache.delete(filename);
    }
  }

  return { requireFrom, purgeIncomplete };
});
