// SPDX-License-Identifier: AGPL-3.0-or-later
// The screens of the package (PR 6.9): the conversation with the house beside it, and a card
// with the house in an answer of the model. Both show the page of the server
// (`sikkatu-api/src/view.rs`), and do for it what a page cannot: say something into the
// conversation, save, open and share a file, bring SikkatuCAD to the screen, start the server
// again.
'use strict';

const kit = require('./kit.js');

/** The route of the screen, as `main.js` registers it. */
const ROUTE = 'toolpkg:sikkatu_house:ui:house';

/** How long the model may answer to what was said, ms: when it is over Operit stops it. */
const ANSWER = 3 * 60 * 60 * 1000;

/** How long the page is kept waiting for a server that starts, ms: it asks again then. */
const START = 15 * 1000;

/** The key that is on its way. */
let coming = null;

/** The drawings that have begun to look for the server, by their `ctx`. */
const begun = new WeakSet();

/** Says `text` into the conversation. */
function say(ctx, text) {
  const sent = Tools.Chat.sendMessage(String(text), undefined, undefined, undefined, {
    runtime: 'main',
    timeout_ms: ANSWER,
  });
  // It resolves once the model has answered; the page has long been told it went.
  Promise.resolve(sent).catch((e) => ctx.showToast(kit.say('not_sent', { why: kit.why(e) })));
  return {};
}

/**
 * What the page of a screen may ask for (`SikkatuHost` in it). It waits for the answer, 20 s at
 * most, so nothing here waits for the model. `more` are the ways of one screen.
 */
function host(ctx, more) {
  // Operit gives the arguments of a call as one list.
  const from = (given) => (Array.isArray(given[0]) ? given[0] : given);
  const file = (then) => async (...given) => {
    const [project, path] = from(given);
    const kept = await kit.keep(String(project), String(path || ''));
    if (then) await then(kept[0]);
    // Of many files nobody reads every name.
    const n = kept.length;
    const all = () => kit.say('saved_all', { n, folder: kit.folder(project) });
    return { told: then ? '' : n > 1 ? all() : kit.say('saved', { path: kept[0] }) };
  };
  return {
    say: (...given) => say(ctx, from(given)[0]),
    open: file((path) => Tools.Files.open(path)),
    share: file((path) => Tools.Files.share(path)),
    save: file(null),
    cad: () => kit.cad(),
    paste: () => ({ text: kit.copied() }),
    async renew() {
      if (!coming) {
        kit.forget();
        coming = kit.pageKey().finally(() => {
          coming = null;
        });
      }
      const later = new Promise((done) => setTimeout(() => done(''), START));
      return { key: await Promise.race([coming, later]) };
    },
    ...more,
  };
}

/** Does, by `ways`, what the page of a card says to its console. */
const heard = (ways) => async (event) => {
  const said = /^sikkatu:(\[.*\])$/.exec(String(event.message));
  const [what, ...given] = said ? JSON.parse(said[1]) : [];
  if (Object.keys(ways).includes(what)) await ways[what](...given);
};

/**
 * The page of the server; until it is there, what is going on, or what is in the way: `view`.
 * Whoever draws it has `begin` called as soon as he is there (`onLoad`): Operit does that for the
 * outermost element alone, and once. When it has made its window anew it does not do it again,
 * though nothing is left of what was here; so what stands in place of the page calls `begin`
 * too, as soon as it has a size.
 *
 * A screen gives the page its `host`. A card in an answer has none, whatever is given to its
 * controller, but its console is heard: `ways` is what the page may ask for there.
 */
function page(ctx, { name, asks, more, ways }) {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const [url, setUrl] = ctx.useState('url', '');
  const [doing, setDoing] = ctx.useState('doing', '');
  const [trouble, setTrouble] = ctx.useState('trouble', '');

  const look = async () => {
    setTrouble('');
    setDoing(kit.say('starting'));
    try {
      const key = await kit.pageKey(setDoing);
      const said = { k: key, l: kit.lang(), ...asks };
      const query = Object.keys(said).map((k) => `${k}=${encodeURIComponent(said[k])}`);
      // What stands after `#` is sent nowhere.
      setUrl(`${kit.address()}/view#${query.join('&')}`);
    } catch (e) {
      setUrl('');
      setTrouble(kit.why(e));
    }
    setDoing('');
  };
  // An answer that is still being written is drawn anew with every piece of it, each time with
  // another `ctx`. Each waits for the same start, and the last one shows the page.
  const begin = async () => {
    if (url || begun.has(ctx)) return;
    begun.add(ctx);
    await look();
  };
  const again = async () => {
    kit.forget();
    await look();
  };

  if (url) {
    const controller = ctx.createWebViewController(name);
    if (more) controller.addJavascriptInterface('SikkatuHost', host(ctx, more));
    const view = UI.WebView({
      key: name,
      fillMaxSize: true,
      url,
      controller,
      ...(ways && { onConsoleMessage: heard({ ...ways, renew: again }) }),
      javaScriptEnabled: true,
      domStorageEnabled: true,
      allowFileAccess: false,
      allowFileAccessFromFileURLs: false,
      allowUniversalAccessFromFileURLs: false,
      supportMultipleWindows: false,
      supportZoom: false,
      // The server was gone before the page came: afterwards the page looks to it itself. The
      // types of Operit do not tell that this comes for whatever a page asks for.
      onReceivedError: (event) => {
        if (event.isMainFrame === false) return;
        kit.forget();
        setUrl('');
        setTrouble(kit.say('no_answer', { why: String(event.description || event.errorCode) }));
      },
    });
    return { view, begin };
  }
  const words = UI.Text({
    text: trouble || doing || kit.say('starting'),
    style: 'bodyMedium',
    color: trouble ? colors.error : colors.onSurfaceVariant,
  });
  // Nothing turns here that nobody has begun: then the user can.
  const below = doing
    ? UI.CircularProgressIndicator({})
    : UI.Button({ text: trouble ? kit.say('again') : kit.say('open'), onClick: again });
  const view = UI.Column(
    {
      fillMaxSize: true,
      padding: 24,
      spacing: 16,
      horizontalAlignment: 'center',
      verticalArrangement: 'center',
      modifier: ctx.Modifier.onSizeChanged(begin),
    },
    [words, below],
  );
  return { view, begin };
}

/** The conversation, and the house beside it; on a narrow screen the house is over it. */
function beside(ctx) {
  const { UI } = ctx;
  const [open, setOpen] = ctx.useState('open', true);
  const close = () => {
    setOpen(false);
    return {};
  };
  const chat = UI.AiChat({ fillMaxSize: true });
  const show = UI.Button({ text: kit.say('open'), onClick: () => setOpen(true) });
  const content = UI.Box(
    { fillMaxSize: true, contentAlignment: 'centerEnd' },
    open ? [chat] : [chat, show],
  );
  const house = page(ctx, { name: 'sikkatu_house', asks: {}, more: { close } });
  return UI.AdaptiveSidePanel(
    {
      fillMaxSize: true,
      onLoad: house.begin,
      open,
      side: house.view,
      onOpenChanged: (now) => setOpen(now === true),
      defaultWidth: 480,
      minWidth: 320,
      minContentWidth: 320,
      breakpoint: 600,
    },
    content,
  );
}

/** The house in an answer of the model: its project is in the tag, and how it is looked at when
    not as a plan. */
function inside(ctx) {
  const { UI } = ctx;
  const [project] = ctx.useState('project', '');
  const [look] = ctx.useState('look', '');
  const house = page(ctx, {
    name: `sikkatu_card_${project}_${look}`,
    asks: { p: project, c: 1, h: 'console', ...(look && { look }) },
    ways: { say: (text) => say(ctx, text), show: () => ctx.navigate(ROUTE) },
  });
  return UI.Box({ fillMaxWidth: true, height: 430, onLoad: house.begin }, house.view);
}

module.exports = { beside, inside };
