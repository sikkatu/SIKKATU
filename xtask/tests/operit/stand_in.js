// SPDX-License-Identifier: AGPL-3.0-or-later
// What Operit gives the scripts of our package (PR 6.9), as far as they ask for it: its tools,
// the way it loads a file, and the context of a screen. What a tablet would do is done by the
// test: `native(name, JSON of the arguments)` gives back `{is}` or `{error}` as JSON.
'use strict';

function asked(name, ...given) {
  const answer = JSON.parse(native(name, JSON.stringify(given)));
  if (answer.error !== undefined) throw new Error(answer.error);
  return answer.is;
}

/** A way of the tools of Operit: each gives a promise. */
const later = (name) => async (...given) => asked(name, ...given);

globalThis.Tools = {
  Net: { http: later('http'), uploadFile: later('upload') },
  System: { terminal: { hiddenExec: later('shell') } },
  Files: {
    exists: later('exists'),
    download: later('download'),
    open: later('open'),
    share: later('share'),
  },
  Chat: { sendMessage: later('chat') },
};
globalThis.ToolPkg = {
  readResource: later('resource'),
  registerUiRoute: (route) => asked('route', route),
  registerNavigationEntry: (entry) => asked('entry', entry),
  registerXmlRenderPlugin: (tag) => asked('tag', { ...tag, function: typeof tag.function }),
};
globalThis.getEnv = (name) => asked('env', name);
globalThis.getLang = () => 'en';
globalThis.Java = {
  type(name) {
    if (name !== 'android.content.res.Resources') throw new Error(`no class ${name}`);
    const locale = { toLanguageTag: () => asked('language') };
    const configuration = { getLocales: () => ({ get: () => locale }) };
    return { getSystem: () => ({ getConfiguration: () => configuration }) };
  },
};
// Nothing here takes so long that a time runs out.
globalThis.setTimeout = () => 0;

const loaded = new Map();

/** The exports of a file of the package, which runs once. */
globalThis.load = (name) => {
  const file = name.replace(/^\.\//, '');
  if (!loaded.has(file)) {
    const module = { exports: {} };
    loaded.set(file, module);
    new Function('module', 'exports', 'require', asked('file', file))(module, module.exports, load);
  }
  return loaded.get(file).exports;
};

/** The screen of `file`: what it draws, and what the page in its web view may ask for. */
globalThis.screen = (file, state = {}) => {
  const kept = new Map(Object.entries(state));
  const page = {};
  const element = (kind) => (props, inside) => ({ kind, ...props, inside: [inside ?? []].flat() });
  const ctx = {
    MaterialTheme: { colorScheme: { error: 'error', onSurfaceVariant: 'soft' } },
    UI: new Proxy({}, { get: (_, kind) => element(kind) }),
    useState(name, first) {
      if (!kept.has(name)) kept.set(name, first);
      return [kept.get(name), (now) => kept.set(name, now)];
    },
    createWebViewController: () => ({
      addJavascriptInterface: (name, ways) => Object.assign(page, { [name]: ways }),
    }),
    navigate: later('navigate'),
    showToast: later('toast'),
  };
  const all = (e) => [e, ...[...e.inside, ...(e.side ? [e.side] : [])].flatMap(all)];
  const draw = () => all(load(file).default(ctx));
  return {
    /** The first element of the kind as it is drawn now. */
    find: (kind) => draw().find((e) => e.kind === kind),
    // Operit gives a way of the page all its arguments as one list.
    page: (way, ...given) => page.SikkatuHost[way](given),
    ways: () => Object.keys(page.SikkatuHost).sort(),
  };
};
