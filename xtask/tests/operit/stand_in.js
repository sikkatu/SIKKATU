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
  Net: { http: later('http'), uploadFile: later('upload'), visit: later('visit') },
  System: { terminal: { hiddenExec: later('shell') }, sleep: later('sleep') },
  Files: {
    exists: later('exists'),
    copy: later('copy'),
    download: later('download'),
    open: later('open'),
    share: later('share'),
    list: later('list'),
    find: later('find'),
    read: later('read'),
    writeBinary: later('write'),
    deleteFile: later('delete'),
  },
  Chat: { sendMessage: later('chat'), call: later('model') },
  SoftwareSettings: {
    getFunctionModelConfig: later('chosen'),
    updateModelConfig: later('set'),
  },
};
globalThis.OPERIT_CLEAN_ON_EXIT_DIR = '/sdcard/Download/Operit/cleanOnExit';
globalThis.ToolPkg = {
  readResource: later('resource'),
  registerUiRoute: (route) => asked('route', route),
  registerNavigationEntry: (entry) => asked('entry', entry),
  registerXmlRenderPlugin: (tag) => asked('tag', { ...tag, function: typeof tag.function }),
};
globalThis.getEnv = (name) => asked('env', name);
globalThis.getLang = () => 'en';
/** An intent of Android: what it is for, and its flags. */
const intentOf = (what) => ({
  what,
  flags: 0,
  addFlags(more) {
    this.flags |= more;
    return this;
  },
});
const classes = {
  'android.content.res.Resources': () => {
    const locale = { toLanguageTag: () => asked('language') };
    const configuration = {
      getLocales: () => ({ get: () => locale }),
      smallestScreenWidthDp: asked('width'),
    };
    return { getSystem: () => ({ getConfiguration: () => configuration }) };
  },
  'android.net.Uri': () => ({ parse: (uri) => uri }),
  'android.content.Intent': () => ({ newInstance: (action, uri) => intentOf(`${action} ${uri}`) }),
};
const activity = {
  getPackageManager: () => ({
    getLaunchIntentForPackage: (id) => (asked('installed', id) ? intentOf(id) : null),
  }),
  startActivity: ({ what, flags }) => asked('start', what, flags),
  getSystemService(name) {
    if (name !== 'clipboard') throw new Error(`no service ${name}`);
    const text = asked('clipboard');
    const item = { coerceToText: () => text };
    const clip = { getItemCount: () => 1, getItemAt: () => item };
    return { getPrimaryClip: () => (text === null ? null : clip) };
  },
};
globalThis.Java = {
  type(name) {
    if (!(name in classes)) throw new Error(`no class ${name}`);
    return classes[name]();
  },
  getActivity() {
    if (asked('hidden')) throw new Error('current activity is null');
    return activity;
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

/**
 * The screen of `file` as Operit 1.12.2 keeps it, in what its types do not tell
 * (`ToolPkgComposeDslScreen.kt`, `XmlRenderPluginRegistry.kt`, `ToolPkgComposeDslWebView.kt`):
 *
 * - `onLoad` is called of the outermost element alone, and once: not again when the window was
 *   made anew (`back`), though the scripts begin from nothing then;
 * - the page of a `card` has no object of its controller, whatever was added to it;
 * - a card is drawn anew, with another `ctx`, for each piece of the answer that is written.
 */
globalThis.screen = (file, { state = {}, card = false, back = false } = {}) => {
  const kept = new Map(Object.entries(state));
  const page = {};
  const element = (kind) => (props, inside) => ({ kind, ...props, inside: [inside ?? []].flat() });
  const modifier = (ways) => ({
    ways,
    onSizeChanged: (way) => modifier([...ways, way]),
  });
  const ctx = {
    MaterialTheme: { colorScheme: { error: 'error', onSurfaceVariant: 'soft' } },
    Modifier: modifier([]),
    UI: new Proxy({}, { get: (_, kind) => element(kind) }),
    useState(name, first) {
      if (!kept.has(name)) kept.set(name, first);
      return [kept.get(name), (now) => kept.set(name, now)];
    },
    createWebViewController: () => ({
      addJavascriptInterface: (name, ways) => Object.assign(page, !card && { [name]: ways }),
    }),
    navigate: later('navigate'),
    showToast: later('toast'),
  };
  const all = (e) => [e, ...[...e.inside, ...(e.side ? [e.side] : [])].flatMap(all)];
  const draw = () => all(load(file).default(ctx));
  /** The first element of the kind as it is drawn now. */
  const find = (kind) => draw().find((e) => e.kind === kind);
  return {
    find,
    /** What Operit does once the screen is there; done when all that began then is. */
    async shown() {
      const drawn = draw();
      const sized = drawn.flatMap((e) => e.modifier?.ways ?? []);
      const loaded = !back && drawn[0].onLoad ? [drawn[0].onLoad] : [];
      await Promise.all([...sized, ...loaded].map((way) => way()));
    },
    /** The same card when more of the answer is there. */
    written: () => screen(file, { state: Object.fromEntries(kept), card, back }),
    // Operit gives a way of the page all its arguments as one list.
    page: (way, ...given) => page.SikkatuHost[way](given),
    ways: () => Object.keys(page.SikkatuHost ?? {}).sort(),
    /** The page has written `message` to its console. */
    console: (message) => find('WebView').onConsoleMessage({ message, level: 'LOG' }),
  };
};
